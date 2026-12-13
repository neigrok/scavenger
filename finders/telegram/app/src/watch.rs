use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use finder::broker::{Broker, Event, Order, OrderId, Registered};
use finder::follower::{Followed, Follower};
use finder::reservations::Reservations;
use llm::claude::{Claude, Config as LlmConfig};
use operator::Operator;
use operator::telegram_bot::{Config as BotConfig, TelegramBot};
use telegram_account::account::{Api, TelegramAccount};
use telegram_actions::account::sign_in::SignIn;
use telegram_actions::ads::read_posts::ReadPosts;
use telegram_actions::chats::watch_chats::WatchChats;
use telegram_actions::deliveries::deliver_post::{DeliverPost, Delivered};
use telegram_actions::finders::register::Register;
use telegram_actions::orders::answer_order::AnswerOrder;
use telegram_actions::orders::match_order::MatchOrder;
use telegram_actions::posts::catch_up::CatchUp;
use telegram_actions::posts::take_change::TakeChange;
use telegram_actions::posts::walk_back::{WalkBack, Walked};
use telegram_actions::repositories::{ChatRepository, PostRepository};
use telegram_actions::telegram::{Joined, Telegram};
use telegram_domain::answer::Answer;
use telegram_domain::chat::{Chat, History};
use telegram_domain::delivery::Delivery;
use telegram_domain::post::Change;
use telegram_domain::query::Query;
use telegram_reader::ad_reader::LlmAdReader;
use telegram_reader::order_reader::LlmOrderReader;
use telegram_store::Database;
use telegram_store::ads::AdStore;
use telegram_store::answers::AnswerStore;
use telegram_store::chats::ChatStore;
use telegram_store::posts::PostStore;
use time::OffsetDateTime;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc;
use tracing::{info, warn};

use crate::config::Settings;
use crate::error::Error;

// posts are read in batches this big: one call to the model each
const BATCH: usize = 25;
// batches read before the finder looks at anything else
const BATCHES_IN_A_ROW: usize = 4;

pub async fn run(settings: &Settings) -> Result<(), Error> {
    // every setting is read before the account signs in, so a missing one fails before anyone is asked anything
    let chats = settings.chats()?;
    let broker_token = settings.broker_token()?;
    let llm_key = settings.llm_key()?;
    let api = Api::new(settings.api_id()?, &settings.api_hash()?);

    let database = Database::open(&settings.database()).await?;

    let bot = Arc::new(TelegramBot::new(BotConfig {
        token: settings.bot_token()?,
        chat: settings.operator_chat()?,
    }));
    let (said_by_operator, said) = mpsc::channel(16);
    let listening = Arc::clone(&bot);
    tokio::spawn(async move { listening.listen(said_by_operator).await });

    let account = TelegramAccount::open(api, &settings.session()).await?;
    let (changed, changes) = mpsc::channel(256);

    let usernames =
        chats.iter().map(|chat| format!("@{}", chat.trim_start_matches('@'))).collect::<Vec<_>>();
    let broker: Arc<dyn Broker> = Arc::new(finder::api::Api::new(finder::api::Config {
        base: settings.broker(),
        token: broker_token,
        finder: settings.client(),
        title: "Telegram".to_owned(),
        description: format!(
            "Things for sale in the Telegram chats {}",
            usernames.join(", ")
        ),
    }));

    let ad_reader = LlmAdReader::new(Box::new(Claude::new(LlmConfig::new(
        &llm_key,
        &settings.ad_model(),
        &settings.fallback_model(),
        "low",
        16_000,
    ))));
    let order_reader = LlmOrderReader::new(
        Box::new(Claude::new(LlmConfig::new(
            &llm_key,
            &settings.order_model(),
            &settings.fallback_model(),
            "high",
            16_000,
        ))),
        &settings.region(),
    );

    let mut watch = Watch {
        account,
        bot: Arc::clone(&bot),
        broker: Arc::clone(&broker),
        chat_names: chats,
        changed,
        chats: database.chats(),
        posts: database.posts(),
        ads: database.ads(),
        answers: database.answers(),
        ad_reader,
        order_reader,
        reservations: Reservations::new(),
        horizon: time::Duration::days(i64::from(settings.horizon_days())),
        watched: Vec::new(),
        orders: BTreeMap::new(),
        pending: VecDeque::new(),
    };

    watch.sign_in().await?;

    let ours = Register::new(&*broker).run().await?;

    info!(offers = ours.offers().len(), "registered with the broker");

    for order in ours.offers() {
        watch.take_order(order).await;
    }

    let (followed_by_broker, followed) = mpsc::channel(64);
    tokio::spawn(Follower::new(Arc::clone(&broker), ours.after()).run(followed_by_broker));

    watch.keep(changes, followed, said).await
}

struct Watch {
    account: TelegramAccount,
    bot: Arc<TelegramBot>,
    broker: Arc<dyn Broker>,
    // the chats to watch, as configured, and where their live changes go
    chat_names: Vec<String>,
    changed: mpsc::Sender<Change>,
    chats: ChatStore,
    posts: PostStore,
    ads: AdStore,
    answers: AnswerStore,
    ad_reader: LlmAdReader,
    order_reader: LlmOrderReader,
    reservations: Reservations,
    horizon: time::Duration,
    watched: Vec<Chat>,
    orders: BTreeMap<OrderId, Query>,
    pending: VecDeque<Order>,
}

impl Watch {
    async fn keep(
        &mut self,
        mut changes: mpsc::Receiver<Change>,
        mut followed: mpsc::Receiver<Followed>,
        mut said: mpsc::Receiver<String>,
    ) -> Result<(), Error> {
        let mut catch_up = tokio::time::interval(Duration::from_secs(300));
        let mut walk = tokio::time::interval(Duration::from_secs(5));
        let mut read = tokio::time::interval(Duration::from_secs(20));
        let mut retry = tokio::time::interval(Duration::from_secs(60));
        // listened to from here on, so a stop that comes while the finder is busy waits for it
        let mut interrupt = signal(SignalKind::interrupt())?;
        let mut terminate = signal(SignalKind::terminate())?;

        loop {
            tokio::select! {
                Some(change) = changes.recv() => self.take_change(change).await,
                Some(followed) = followed.recv() => self.take_followed(followed).await,
                Some(text) = said.recv() => self.answer_operator(&text).await,
                _ = catch_up.tick() => self.catch_up().await,
                _ = walk.tick() => self.walk_back().await,
                _ = read.tick() => self.read().await,
                _ = retry.tick() => self.retry().await,
                _ = interrupt.recv() => break,
                _ = terminate.recv() => break,
            }
        }

        self.bot.tell("The finder stopped.").await?;

        Ok(())
    }

    async fn take_change(&mut self, change: Change) {
        if let Err(error) =
            TakeChange::new(&self.posts, &self.chats).run(change, OffsetDateTime::now_utc()).await
        {
            warn!(%error, "a change in a chat can't be mirrored");
        }
    }

    async fn take_followed(&mut self, followed: Followed) {
        match followed {
            Followed::Event(Event::Published(order)) => self.take_order(&order).await,
            Followed::Event(Event::Ended(order)) => {
                self.orders.remove(&order);
                self.pending.retain(|pending| pending.id() != order);
                self.reservations.forget(order).await;

                info!(order = %order, "the order ended");
            }
            Followed::Registered(registered) => self.take_registered(registered).await,
        }
    }

    // the broker's log was cut over: its offers stand for what happened meanwhile
    async fn take_registered(&mut self, registered: Registered) {
        let offers = registered.offers().iter().copied().collect::<BTreeSet<_>>();

        self.orders.retain(|order, _| offers.contains(order));
        self.pending.retain(|pending| offers.contains(&pending.id()));

        for order in offers {
            let waiting = self.pending.iter().any(|pending| pending.id() == order);

            if self.orders.contains_key(&order) || waiting {
                continue;
            }

            match self.broker.order(order).await {
                Ok(Some(order)) => self.take_order(&order).await,
                Ok(None) => {}
                Err(error) => warn!(%error, order = %order, "an offer can't be read"),
            }
        }
    }

    // an order is answered, and a yes is handed what the chats already have for it
    async fn take_order(&mut self, order: &Order) {
        let answered = AnswerOrder::new(
            &*self.broker,
            &self.order_reader,
            &self.answers,
            &self.chats,
        )
        .run(order)
        .await;

        let query = match answered {
            Ok(Answer::Yes { query, .. }) => query,
            Ok(Answer::No { reason }) => {
                info!(order = %order.id(), reason, "the order was answered no");
                return;
            }
            Err(error) => {
                warn!(%error, order = %order.id(), "the order can't be answered yet");
                self.pending.push_back(order.clone());
                return;
            }
        };

        info!(order = %order.id(), "the order was answered yes");

        let since = OffsetDateTime::now_utc() - self.horizon;
        let matched = MatchOrder::new(&self.ads, &self.chats).run(&query, since).await;

        self.orders.insert(order.id(), query);

        match matched {
            Ok(deliveries) => self.deliver(order.id(), &deliveries).await,
            Err(error) => {
                warn!(%error, order = %order.id(), "the posts for the order can't be matched")
            }
        }
    }

    async fn deliver(&self, order: OrderId, deliveries: &[Delivery]) {
        let action = DeliverPost::new(
            &*self.broker,
            &self.reservations,
            &self.account,
            &self.posts,
            &self.chats,
        );

        for delivery in deliveries {
            match action.run(order, delivery).await {
                Ok(Delivered::Sent(slot)) => {
                    info!(order = %order, slot = %slot, post = delivery.url(), "delivered")
                }
                Ok(Delivered::Held | Delivered::Moot) => {}
                Err(error) => {
                    warn!(%error, order = %order, post = delivery.url(), "a delivery failed")
                }
            }
        }
    }

    // the live updates miss what happened while the finder was away, or disconnected
    async fn catch_up(&mut self) {
        for index in 0..self.watched.len() {
            let chat = self.watched[index].clone();

            match CatchUp::new(&self.account, &self.posts, &self.chats).run(&chat).await {
                Ok(caught) => {
                    if !caught.posts().is_empty() {
                        info!(
                            chat = chat.username(),
                            posts = caught.posts().len(),
                            "caught up"
                        );
                    }

                    self.watched[index] = caught.chat().clone();
                }
                Err(error) => {
                    warn!(%error, chat = chat.username(), "the chat can't be caught up");
                    self.sign_in_again().await;
                }
            }
        }
    }

    // signs the account in if it isn't, follows what it is sent as it's written, and joins the chats it watches
    async fn sign_in(&mut self) -> Result<(), Error> {
        SignIn::new(&self.account, &*self.bot).run().await?;

        if let Err(error) = self.account.follow(self.changed.clone()).await {
            warn!(%error, "the account's updates can't be followed: the chats are caught up every few minutes instead");
        }

        let joined = WatchChats::new(&self.account, &self.chats).run(&self.chat_names).await?;

        self.watched = joined.iter().map(|joined| joined.chat().clone()).collect();

        let mut lines = Vec::new();

        for joined in &joined {
            match joined {
                Joined::Member(chat) => lines.push(format!("Watching @{}.", chat.username())),
                Joined::Requested(chat) => lines.push(format!(
                    "Watching @{}, which the account asked to join: until its admins let it in, its posts are caught up every 5 minutes, not as they're written.",
                    chat.username()
                )),
            }
        }

        self.bot.tell(&lines.join("\n")).await?;

        Ok(())
    }

    async fn sign_in_again(&mut self) {
        match self.account.signed_in_as().await {
            Ok(Some(_)) | Err(_) => {}
            Ok(None) => {
                if let Err(error) = self.sign_in().await {
                    warn!(%error, "the account can't sign in again");
                }
            }
        }
    }

    // the account leaves Telegram's devices and this session; another account, or the same, signs in in its place
    async fn sign_out(&mut self) {
        let signed_out = match self.account.sign_out().await {
            Ok(signed_out) => signed_out,
            Err(error) => {
                if let Err(error) =
                    self.bot.tell(&format!("The account can't sign out: {error}")).await
                {
                    warn!(%error, "the operator can't be told the account didn't sign out");
                }

                return;
            }
        };

        self.account = signed_out;

        info!("the account signed out");

        let usernames =
            self.watched.iter().map(|chat| format!("@{}", chat.username())).collect::<Vec<_>>();
        let told = format!(
            "Signed out: the finder's session is gone from the account's devices. The account is still in {}: leave it yourself if you like.",
            usernames.join(" and ")
        );

        if let Err(error) = self.bot.tell(&told).await {
            warn!(%error, "the operator can't be told the account signed out");
        }

        if let Err(error) = self.sign_in().await {
            warn!(%error, "the account signed out, and the next doesn't watch the chats yet");

            if let Err(error) =
                self.bot.tell(&format!("The chats aren't watched yet: {error}")).await
            {
                warn!(%error, "the operator can't be told the chats aren't watched");
            }
        }
    }

    async fn walk_back(&mut self) {
        let Some(index) = self.watched.iter().position(|chat| chat.history() == History::Walking)
        else {
            return;
        };

        let chat = self.watched[index].clone();

        match WalkBack::new(&self.account, &self.posts, &self.chats).run(&chat).await {
            Ok(Walked::Page(_)) => {}
            Ok(Walked::Complete(complete)) => {
                info!(
                    chat = chat.username(),
                    "the chat's whole history is mirrored"
                );
                self.watched[index] = complete;
            }
            Err(error) => {
                warn!(%error, chat = chat.username(), "the chat's history can't be walked back")
            }
        }
    }

    // reads what was posted within the horizon, and hands what it finds to the orders it fits
    async fn read(&mut self) {
        let since = OffsetDateTime::now_utc() - self.horizon;

        for _ in 0..BATCHES_IN_A_ROW {
            let fresh = match ReadPosts::new(&self.posts, &self.ads, &self.ad_reader)
                .run(since, BATCH)
                .await
            {
                Ok(fresh) => fresh,
                Err(error) => {
                    warn!(%error, "the posts can't be read");
                    return;
                }
            };

            if fresh.is_empty() {
                return;
            }

            info!(ads = fresh.len(), "read posts");

            for (order, query) in &self.orders {
                let deliveries = query.deliveries(&fresh, &self.watched);

                self.deliver(*order, &deliveries).await;
            }
        }
    }

    async fn retry(&mut self) {
        let waiting = std::mem::take(&mut self.pending);

        for order in waiting {
            if order.active_until() > OffsetDateTime::now_utc() {
                self.take_order(&order).await;
            }
        }
    }

    async fn answer_operator(&mut self, text: &str) {
        let (command, words) = text.trim().split_once(' ').unwrap_or((text.trim(), ""));

        let answer = match command {
            "/status" => self.status().await,
            "/search" => self.search(words.trim()).await,
            "/sign_out" => return self.sign_out().await,
            _ => "I know /status, /search with the words to find, and /sign_out to sign the account out."
                .to_owned(),
        };

        if let Err(error) = self.bot.tell(&answer).await {
            warn!(%error, "the operator can't be answered");
        }
    }

    async fn status(&self) -> String {
        let mut lines = match self.account.signed_in_as().await {
            Ok(Some(name)) => vec![format!("Signed in as {name}.")],
            Ok(None) => vec!["Signed out.".to_owned()],
            Err(error) => vec![format!("The account can't be reached: {error}")],
        };

        for chat in &self.watched {
            let history = match chat.history() {
                History::Walking => "walking back its history",
                History::Complete => "its whole history",
            };

            match self.posts.count(chat.id()).await {
                Ok(count) => lines.push(format!(
                    "@{}: {count} posts mirrored, {history}.",
                    chat.username()
                )),
                Err(error) => lines.push(format!(
                    "@{}: {history}; its posts can't be counted: {error}",
                    chat.username()
                )),
            }
        }

        lines.push(format!(
            "Answering yes to {} orders; {} wait to be answered.",
            self.orders.len(),
            self.pending.len()
        ));

        lines.join("\n")
    }

    async fn search(&self, words: &str) -> String {
        if words.is_empty() {
            return "Say the words to find: /search sofa".to_owned();
        }

        let found = match self.posts.search(words, 10).await {
            Ok(found) => found,
            Err(error) => return format!("The search failed: {error}"),
        };

        let chats = match self.chats.all().await {
            Ok(chats) => chats,
            Err(error) => return format!("The search failed: {error}"),
        };

        if found.is_empty() {
            return format!("No post says \"{words}\".");
        }

        let lines = found
            .iter()
            .map(|post| {
                let username = chats
                    .iter()
                    .find(|chat| chat.id() == post.id().chat())
                    .map_or("unknown", |chat| chat.username());
                let opening = post.text().chars().take(80).collect::<String>().replace('\n', " ");

                format!("https://t.me/{username}/{} {opening}", post.id().number())
            })
            .collect::<Vec<_>>();

        lines.join("\n")
    }
}
