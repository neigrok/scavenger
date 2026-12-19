use std::time::Duration;

use counterparty::taking::open_orders::OpenOrders;
use operator::{Command, Operator, Said};
use telegram_account::account::TelegramAccount;
use telegram_actions::account::sign_in::SignIn;
use telegram_actions::chats::watch_chats::WatchChats;
use telegram_actions::posts::catch_up::CatchUp;
use telegram_actions::posts::take_change::TakeChange;
use telegram_actions::posts::walk_back::{WalkBack, Walked};
use telegram_actions::repositories::{ChatRepository, PostRepository};
use telegram_actions::telegram::{Joined, Telegram};
use telegram_domain::chat::{Chat, History};
use telegram_domain::post::Change;
use telegram_domain::query::Asked;
use time::OffsetDateTime;
use tokio::sync::mpsc;
use tracing::{info, warn};

use crate::error::Error;

// keeps the watched chats mirrored through the counterparty's account, and answers its operator, who signs the account in
// and out
pub struct Mirror<'a> {
    account: &'a TelegramAccount,
    operator: &'a dyn Operator,
    posts: &'a dyn PostRepository,
    chats: &'a dyn ChatRepository,
    orders: &'a OpenOrders<Asked>,
    // the chats to watch, as configured, and where their live changes go
    chat_names: Vec<String>,
    changed: mpsc::Sender<Change>,
    watched: Vec<Chat>,
}

impl<'a> Mirror<'a> {
    pub fn new(
        account: &'a TelegramAccount,
        operator: &'a dyn Operator,
        posts: &'a dyn PostRepository,
        chats: &'a dyn ChatRepository,
        orders: &'a OpenOrders<Asked>,
        chat_names: Vec<String>,
        changed: mpsc::Sender<Change>,
    ) -> Self {
        Self {
            account,
            operator,
            posts,
            chats,
            orders,
            chat_names,
            changed,
            watched: Vec::new(),
        }
    }

    // goes on from an account signed in, and never ends
    pub async fn run(
        &mut self,
        mut changes: mpsc::Receiver<Change>,
        mut said: mpsc::Receiver<Said>,
    ) {
        let mut catch_up = tokio::time::interval(Duration::from_secs(300));
        let mut walk = tokio::time::interval(Duration::from_secs(5));

        loop {
            tokio::select! {
                Some(change) = changes.recv() => self.take_change(change).await,
                Some(said) = said.recv() => match said {
                    Said::Command(command) => self.answer_operator(&command).await,
                    // the counterparty puts no question: its asks wait for their answers
                    Said::Answer { .. } => warn!("the operator answered a question the counterparty no longer waits for"),
                },
                _ = catch_up.tick() => self.catch_up().await,
                _ = walk.tick() => self.walk_back().await,
            }
        }
    }

    async fn take_change(&mut self, change: Change) {
        if let Err(error) =
            TakeChange::new(self.posts, self.chats).run(change, OffsetDateTime::now_utc()).await
        {
            warn!(%error, "a change in a chat can't be mirrored");
        }
    }

    // the live updates miss what happened while the counterparty was away, or disconnected
    async fn catch_up(&mut self) {
        for index in 0..self.watched.len() {
            let chat = self.watched[index].clone();

            match CatchUp::new(self.account, self.posts, self.chats).run(&chat).await {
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
    pub async fn sign_in(&mut self) -> Result<(), Error> {
        SignIn::new(self.account, self.operator).run().await?;

        if let Err(error) = self.account.follow(self.changed.clone()).await {
            warn!(%error, "the account's updates can't be followed: the chats are caught up every few minutes instead");
        }

        let joined = WatchChats::new(self.account, self.chats).run(&self.chat_names).await?;

        self.watched = joined.iter().map(|joined| joined.chat().clone()).collect();

        // a chat it is a member of is watched as it should be; one it waits to be let into is the operator's to know
        let mut lines = Vec::new();
        for joined in &joined {
            match joined {
                Joined::Member(chat) => info!(chat = chat.username(), "watching"),
                Joined::Requested(chat) => lines.push(format!(
                    "Watching @{}, which the account asked to join: until its admins let it in, its posts are caught up every 5 minutes, not as they're written.",
                    chat.username()
                )),
            }
        }

        if !lines.is_empty() {
            self.operator.tell(&lines.join("\n")).await?;
        }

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
        if let Err(error) = self.account.sign_out().await {
            if let Err(error) =
                self.operator.tell(&format!("The account can't sign out: {error}")).await
            {
                warn!(%error, "the operator can't be told the account didn't sign out");
            }

            return;
        }

        info!("the account signed out");

        let usernames =
            self.watched.iter().map(|chat| format!("@{}", chat.username())).collect::<Vec<_>>();
        let told = format!(
            "Signed out: the Telegram counterparty's session is gone from the account's devices. The account is still in {}: leave it yourself if you like.",
            usernames.join(" and ")
        );

        if let Err(error) = self.operator.tell(&told).await {
            warn!(%error, "the operator can't be told the account signed out");
        }

        if let Err(error) = self.sign_in().await {
            warn!(%error, "the account signed out, and the next doesn't watch the chats yet");

            if let Err(error) =
                self.operator.tell(&format!("The chats aren't watched yet: {error}")).await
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

        match WalkBack::new(self.account, self.posts, self.chats).run(&chat).await {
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

    // the commands named to maintenance in serve, and no other, come here
    async fn answer_operator(&mut self, command: &Command) {
        let answer = match command.name() {
            "status" => self.status().await,
            "search" => self.search(command.words().trim()).await,
            "sign_out" => return self.sign_out().await,
            other => format!("/{other} is no command of the Telegram counterparty."),
        };

        if let Err(error) = self.operator.tell(&answer).await {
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
            self.orders.all().len(),
            self.orders.waiting()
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
