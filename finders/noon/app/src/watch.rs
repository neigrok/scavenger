use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use finder::api::{Api, Config as BrokerConfig};
use finder::broker::{Broker, OrderId};
use finder::follower::{Followed, Follower};
use finder::open_orders::OpenOrders;
use finder::orders::follow_orders::FollowOrders;
use finder::reservations::Reservations;
use llm::claude::{Claude, Config as LlmConfig};
use llm::remembering::Remembering;
use noon_actions::orders::judge_order::JudgeOrder;
use noon_actions::searches::run_searches::RunSearches;
use noon_actions::site::Site;
use noon_domain::search::Query;
use noon_domain::told::Told;
use noon_reader::llm_order_reader::LlmOrderReader;
use noon_site::{Config as SiteConfig, NoonSite};
use noon_store::Store;
use time::OffsetDateTime;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc;
use tokio::time::MissedTickBehavior;

use crate::config::Settings;
use crate::error::Error;

// a run that left a search unread, as a challenge can, is followed by another this soon
const UNREAD_AGAIN: Duration = Duration::from_secs(10 * 60);

pub async fn run(settings: &Settings) -> Result<(), Error> {
    // every setting is read before anything starts, so a missing one fails first
    let broker_token = settings.broker_token()?;
    let llm_key = settings.llm_key()?;
    let profiles = settings.profiles()?;

    let store = Store::open(&settings.database()).await?;

    let broker: Arc<dyn Broker> = Arc::new(Api::new(BrokerConfig {
        base: settings.broker(),
        token: broker_token,
        finder: settings.client(),
        title: "noon.com".to_owned(),
        description:
            "New things of nearly every kind sold on noon.com in the UAE, some electronics renewed"
                .to_owned(),
    }));

    let site = NoonSite::new(SiteConfig {
        profiles,
        cookies: settings.cookies(),
        proxy: settings.proxy(),
        solver_key: settings.solver_key(),
        ..SiteConfig::default()
    })?;

    let claude = Claude::new(LlmConfig::new(
        &llm_key,
        &settings.order_model(),
        &settings.fallback_model(),
        "high",
        8000,
    ));
    let remembered_answers = store.remembered_answers(&claude.model_and_effort());
    let model = Remembering::new(Box::new(claude), Box::new(remembered_answers));
    let reader = LlmOrderReader::new(&model);

    let mut watch = Watch {
        broker: &*broker,
        site: &site,
        judge: JudgeOrder::new(&reader),
        answers: &store,
        orders: OpenOrders::new(),
        reservations: Reservations::new(),
        told: BTreeMap::new(),
    };

    let (followed, inbox) = mpsc::channel(64);
    tokio::spawn(Follower::new(Arc::clone(&broker)).run(followed));

    watch.keep(inbox, settings.search_every()).await
}

// noon is searched for the orders only: an order's searches are run as it is answered yes, then again and again
// until it ends. No open order, no search
struct Watch<'a> {
    broker: &'a dyn Broker,
    site: &'a dyn Site,
    judge: JudgeOrder<'a>,
    answers: &'a Store,
    orders: OpenOrders<Query>,
    reservations: Reservations,
    told: BTreeMap<OrderId, Told>,
}

impl Watch<'_> {
    async fn keep(
        &mut self,
        mut inbox: mpsc::Receiver<Followed>,
        search_every: Duration,
    ) -> Result<(), Error> {
        let mut search = tokio::time::interval(search_every);
        // a run that outlasts the wait is followed by a whole wait, not by another run at once
        search.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut retry = tokio::time::interval(Duration::from_secs(60));
        // listened to from here on, so a stop that comes while the finder is busy waits for it
        let mut interrupt = signal(SignalKind::interrupt())?;
        let mut terminate = signal(SignalKind::terminate())?;

        loop {
            let unread = tokio::select! {
                followed = inbox.recv() => {
                    let Some(followed) = followed else {
                        return Ok(());
                    };

                    self.follow(followed).await
                }
                _ = search.tick() => self.search_all().await,
                _ = retry.tick() => self.retry().await,
                _ = interrupt.recv() => return Ok(()),
                _ = terminate.recv() => return Ok(()),
            };

            if unread > 0 {
                search.reset_after(search_every.min(UNREAD_AGAIN));
            }
        }
    }

    async fn follow(&mut self, followed: Followed) -> usize {
        let opened = FollowOrders::new(self.broker, &self.judge, self.answers, &self.reservations)
            .run(&mut self.orders, followed)
            .await;

        self.search(&opened).await
    }

    async fn retry(&mut self) -> usize {
        let opened = FollowOrders::new(self.broker, &self.judge, self.answers, &self.reservations)
            .retry(&mut self.orders, OffsetDateTime::now_utc())
            .await;

        self.search(&opened).await
    }

    async fn search_all(&mut self) -> usize {
        let orders = self.orders.all().map(|open| open.id()).collect::<Vec<_>>();

        self.told.retain(|order, _| orders.contains(order));
        self.search(&orders).await
    }

    async fn search(&mut self, orders: &[OrderId]) -> usize {
        let open = orders.iter().filter_map(|order| self.orders.get(*order)).collect::<Vec<_>>();

        RunSearches::new(self.broker, &self.reservations, self.site)
            .run(&open, &mut self.told)
            .await
    }
}
