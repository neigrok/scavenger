use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use dubizzle_actions::deliveries::deliver_listing::{DeliverListing, Delivered};
use dubizzle_actions::orders::judge_order::JudgeOrder;
use dubizzle_actions::searches::hot_searches::HotSearches;
use dubizzle_actions::searches::read_search::ReadSearch;
use dubizzle_actions::site::Site;
use dubizzle_domain::index::Index;
use dubizzle_domain::listing::Listing;
use dubizzle_domain::query::Query;
use dubizzle_domain::search::Search;
use dubizzle_reader::LlmOrderReader;
use dubizzle_site::{Config as SiteConfig, DubizzleSite};
use dubizzle_store::Store;
use finder::api::{Api, Config as BrokerConfig};
use finder::broker::{Broker, OrderId};
use finder::follower::{Followed, Follower};
use finder::open_orders::OpenOrders;
use finder::orders::follow_orders::FollowOrders;
use finder::reservations::Reservations;
use llm::claude::{Claude, Config as LlmConfig};
use time::OffsetDateTime;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc;
use tracing::{info, warn};

use crate::config::Settings;
use crate::error::Error;

pub async fn run(settings: &Settings) -> Result<(), Error> {
    // every setting is read before anything starts, so a missing one fails first
    let broker_token = settings.broker_token()?;
    let llm_key = settings.llm_key()?;

    let store = Store::open(&settings.database()).await?;

    let broker: Arc<dyn Broker> = Arc::new(Api::new(BrokerConfig {
        base: settings.broker(),
        token: broker_token,
        finder: settings.client(),
        title: "Dubizzle".to_owned(),
        description: "Cars, property and everything else for sale or rent on dubizzle.com"
            .to_owned(),
    }));

    let site = DubizzleSite::new(SiteConfig {
        chrome: settings.chrome(),
        headless: settings.headless(),
        profile: Some(settings.database().with_file_name("dubizzle-browser")),
        ..SiteConfig::default()
    });

    let claude = Claude::new(LlmConfig::new(
        &llm_key,
        &settings.order_model(),
        &settings.fallback_model(),
        "high",
        8000,
    ));
    let reader = LlmOrderReader::new(&claude);

    let mut watch = Watch {
        broker: &*broker,
        site: &site,
        judge: JudgeOrder::new(&reader),
        answers: &store,
        orders: OpenOrders::new(),
        index: Index::new(),
        reservations: Reservations::new(),
        undelivered: Vec::new(),
    };

    let (followed, inbox) = mpsc::channel(64);
    tokio::spawn(Follower::new(Arc::clone(&broker)).run(followed));

    watch.keep(inbox, settings.search_every()).await
}

// Dubizzle is searched for the orders only: an order's searches are read as it is answered yes, then again
// every few minutes while it is hot, and what they bring that's new goes to it. No hot order, no search
struct Watch<'a> {
    broker: &'a dyn Broker,
    site: &'a dyn Site,
    judge: JudgeOrder<'a>,
    answers: &'a Store,
    orders: OpenOrders<Query>,
    index: Index,
    reservations: Reservations,
    // the deliveries that failed, tried again while their order is open
    undelivered: Vec<(OrderId, Search, Listing)>,
}

impl Watch<'_> {
    async fn keep(
        &mut self,
        mut inbox: mpsc::Receiver<Followed>,
        search_every: Duration,
    ) -> Result<(), Error> {
        let mut search = tokio::time::interval(search_every);
        let mut retry = tokio::time::interval(Duration::from_secs(60));
        // listened to from here on, so a stop that comes while the finder is busy waits for it
        let mut interrupt = signal(SignalKind::interrupt())?;
        let mut terminate = signal(SignalKind::terminate())?;

        loop {
            tokio::select! {
                followed = inbox.recv() => {
                    let Some(followed) = followed else {
                        return Ok(());
                    };

                    self.follow(followed).await;
                }
                _ = search.tick() => self.search_hot().await,
                _ = retry.tick() => self.retry().await,
                _ = interrupt.recv() => return Ok(()),
                _ = terminate.recv() => return Ok(()),
            }
        }
    }

    async fn follow(&mut self, followed: Followed) {
        let opened = FollowOrders::new(self.broker, &self.judge, self.answers, &self.reservations)
            .run(&mut self.orders, followed)
            .await;

        self.open(&opened).await;
    }

    async fn retry(&mut self) {
        let opened = FollowOrders::new(self.broker, &self.judge, self.answers, &self.reservations)
            .retry(&mut self.orders, OffsetDateTime::now_utc())
            .await;

        self.open(&opened).await;

        for (order, search, listing) in std::mem::take(&mut self.undelivered) {
            if self.orders.get(order).is_some() {
                self.deliver(order, &search, &listing).await;
            }
        }
    }

    // an order just answered yes gets what its searches already found, and its searches not read yet are read
    async fn open(&mut self, opened: &[OrderId]) {
        let now = OffsetDateTime::now_utc();
        let mut unread = BTreeSet::new();

        for order in opened {
            let Some(open) = self.orders.get(*order) else {
                continue;
            };

            let query = open.query().clone();

            if !query.is_hot(now) {
                continue;
            }

            for search in query.searches() {
                if !self.index.is_indexed(search) {
                    unread.insert(search.clone());
                    continue;
                }

                let found = self
                    .index
                    .listings(search)
                    .into_iter()
                    .filter(|listing| search.admits(listing))
                    .cloned()
                    .collect::<Vec<_>>();

                for listing in found {
                    self.deliver(*order, search, &listing).await;
                }
            }
        }

        let hot = HotSearches::new(&self.orders, now);

        self.search(&unread, &hot).await;
    }

    // the searches no order keeps hot are dropped; the rest are read again
    async fn search_hot(&mut self) {
        let hot = HotSearches::new(&self.orders, OffsetDateTime::now_utc());
        let searches = hot.searches();

        self.index.retain(&searches);
        self.search(&searches, &hot).await;
    }

    // reads each search, and hands what it brought that's new to every hot order that wants it
    async fn search(&mut self, searches: &BTreeSet<Search>, hot: &HotSearches) {
        for search in searches {
            let read = match ReadSearch::new(self.site).run(search, &self.index).await {
                Ok(read) => read,
                Err(error) => {
                    warn!(%error, search = search.describe(), "the search can't be read");
                    continue;
                }
            };

            let news = self.index.add(search, &read);

            if !news.is_empty() {
                info!(search = search.describe(), listings = news.len(), "found");
            }

            for listing in news.iter().filter(|listing| search.admits(listing)) {
                for order in hot.orders(search) {
                    self.deliver(*order, search, listing).await;
                }
            }
        }
    }

    async fn deliver(&mut self, order: OrderId, search: &Search, listing: &Listing) {
        let delivered = DeliverListing::new(self.broker, &self.reservations, self.site)
            .run(order, search, listing, OffsetDateTime::now_utc())
            .await;

        match delivered {
            Ok(Delivered::Sent(slot)) => {
                info!(%order, %slot, listing = listing.url(), "delivered")
            }
            Ok(Delivered::Held | Delivered::Moot) => {}
            Err(error) => {
                warn!(%error, %order, listing = listing.url(), "the delivery failed, and is tried again");

                self.undelivered.push((order, search.clone(), listing.clone()));
            }
        }
    }
}
