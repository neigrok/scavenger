use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use carswitch_actions::catalogue::ReadCatalogue;
use carswitch_actions::deliveries::DeliverAd;
use carswitch_actions::finders::Register;
use carswitch_actions::index::{CheckLatest, RefreshHotAds, WalkSite};
use carswitch_actions::orders::{AnswerOrder, Delivery, MatchOrder};
use carswitch_domain::ad::ListingId;
use carswitch_domain::catalogue::Catalogue;
use carswitch_domain::heat::HeatRules;
use carswitch_domain::index::{Changed, Index, Refresh};
use carswitch_domain::query::CarQuery;
use carswitch_reader::LlmOrderReader;
use carswitch_site::Site;
use carswitch_store::Store;
use finder::api::{Api, Config as BrokerConfig};
use finder::broker::{Broker, Event, Order, OrderId, Registered, Seq};
use finder::follower::{Followed, Follower};
use finder::reservations::Reservations;
use llm::claude::{Claude, Config as LlmConfig};
use time::OffsetDateTime;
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
        title: "CarSwitch".to_owned(),
        description: "Used cars for sale on carswitch.com".to_owned(),
    }));

    let site = Site::new(carswitch_site::Config {
        solver_key: settings.solver_key(),
        chrome: settings.chrome(),
        headless: settings.headless(),
        ..carswitch_site::Config::default()
    });

    let claude = Claude::new(LlmConfig::new(
        &llm_key,
        &settings.order_model(),
        &settings.fallback_model(),
        "high",
        8000,
    ));

    let reader = LlmOrderReader::new(&claude);
    let catalogue = ReadCatalogue::new(&site).run().await?;

    let mut watch = Watch {
        broker: &*broker,
        site: &site,
        reader: &reader,
        answers: &store,
        catalogue: &catalogue,
        index: Index::new(),
        orders: BTreeMap::new(),
        deliveries: VecDeque::new(),
        pending: VecDeque::new(),
        reservations: Reservations::new(),
        rules: HeatRules::default(),
    };

    let after = watch.start().await?;

    let (followed, inbox) = mpsc::channel(64);
    tokio::spawn(Follower::new(Arc::clone(&broker), after).run(followed));

    watch.keep(inbox, settings).await
}

struct Watch<'a> {
    broker: &'a dyn Broker,
    site: &'a Site,
    reader: &'a LlmOrderReader<'a>,
    answers: &'a Store,
    catalogue: &'a Catalogue,
    index: Index,
    orders: BTreeMap<OrderId, CarQuery>,
    deliveries: VecDeque<Delivery>,
    pending: VecDeque<Order>,
    reservations: Reservations,
    rules: HeatRules,
}

impl<'a> Watch<'a> {
    async fn start(&mut self) -> Result<Seq, Error> {
        let ours = Register::new(self.broker).run().await?;

        info!(offers = ours.offers().len(), "registered");

        self.walk().await?;

        // a delivery keeps its ad hot only within the rules' window, so older findings would heat nothing
        if let Some(window) = self.rules.delivered_window() {
            let since = OffsetDateTime::now_utc() - window;

            for finding in self.broker.findings_since(since).await? {
                let Some(listing) =
                    finding.reference().and_then(|reference| reference.parse().ok())
                else {
                    continue;
                };

                self.index.delivered(ListingId::new(listing), finding.closed_at());
            }
        }

        for order in ours.offers() {
            if let Err(error) = self.watch_order(order.clone()).await {
                warn!(%error, order = %order.id(), "an offer could not be answered yet");

                self.pending.push_back(order.clone());
            }
        }

        Ok(ours.after())
    }

    async fn keep(
        &mut self,
        mut inbox: mpsc::Receiver<Followed>,
        settings: &Settings,
    ) -> Result<(), Error> {
        let mut latest = tokio::time::interval(settings.latest_every());
        let mut hot = tokio::time::interval(settings.hot_every());
        let mut walk = tokio::time::interval(settings.walk_every());
        let mut retry = tokio::time::interval(Duration::from_secs(15));

        loop {
            tokio::select! {
                followed = inbox.recv() => {
                    match followed {
                        Some(Followed::Event(event)) => self.event(event).await,
                        Some(Followed::Registered(registered)) => self.reconcile(registered).await,
                        None => return Ok(()),
                    }
                }
                _ = latest.tick() => {
                    if let Err(error) = self.check_latest().await {
                        warn!(%error, "the latest check failed");
                    }
                }
                _ = hot.tick() => {
                    if let Err(error) = self.refresh_hot().await {
                        warn!(%error, "the hot ads could not be read");
                    }
                }
                _ = walk.tick() => {
                    if let Err(error) = self.walk().await {
                        warn!(%error, "the walk failed");
                    }
                }
                _ = retry.tick() => self.retry().await,
            }

            while let Some(delivery) = self.deliveries.pop_front() {
                if let Err(error) = self.deliver(delivery).await {
                    warn!(%error, "a delivery failed");
                }
            }
        }
    }

    async fn event(&mut self, event: Event) {
        match event {
            Event::Published(order) => {
                let id = order.id();

                if let Err(error) = self.watch_order(order).await {
                    warn!(%error, order = %id, "an order could not be answered");
                }
            }
            Event::Ended(order) => self.end(order).await,
        }
    }

    // the broker's log changed under the cursor: its offers now are the orders to watch
    async fn reconcile(&mut self, registered: Registered) {
        let offered = registered.offers().iter().copied().collect::<BTreeSet<_>>();
        let watched = self
            .orders
            .keys()
            .copied()
            .chain(self.pending.iter().map(Order::id))
            .collect::<BTreeSet<_>>();

        for order in &watched - &offered {
            self.end(order).await;
        }

        for order in &offered - &watched {
            match self.broker.order(order).await {
                Ok(Some(offer)) => {
                    if let Err(error) = self.watch_order(offer).await {
                        warn!(%error, %order, "an offer could not be answered");
                    }
                }
                Ok(None) => {}
                Err(error) => warn!(%error, %order, "an offer could not be read"),
            }
        }
    }

    async fn end(&mut self, order: OrderId) {
        self.orders.remove(&order);
        self.pending.retain(|pending| pending.id() != order);
        self.reservations.forget(order).await;

        info!(%order, "the order ended");
    }

    async fn retry(&mut self) {
        let waiting = std::mem::take(&mut self.pending);

        for order in waiting {
            if let Err(error) = self.watch_order(order.clone()).await {
                warn!(%error, order = %order.id(), "an order is still unanswered");

                self.pending.push_back(order);
            }
        }
    }

    async fn watch_order(&mut self, order: Order) -> Result<(), Error> {
        let answered = AnswerOrder::new(self.broker, self.reader, self.answers)
            .run(&order, self.catalogue)
            .await?;

        info!(order = %order.id(), "answered: {}", answered.answer().reason());

        let Some(query) = answered.answer().query() else {
            return Ok(());
        };

        self.orders.insert(order.id(), query.clone());

        self.deliveries.extend(MatchOrder::new(&self.index).for_order(order.id(), query));

        Ok(())
    }

    async fn check_latest(&mut self) -> Result<(), Error> {
        let found = CheckLatest::new(self.site).run(&self.index).await?;
        let changed = self.index.apply(Refresh::Latest(&found), OffsetDateTime::now_utc());

        self.matched(&changed);

        Ok(())
    }

    async fn refresh_hot(&mut self) -> Result<(), Error> {
        let now = OffsetDateTime::now_utc();
        let orders = self.active();
        let reads =
            RefreshHotAds::new(self.site, &self.index, &self.rules).run(&orders, now).await?;

        for read in reads {
            let changed = self.index.apply(
                Refresh::Read {
                    listing: read.listing(),
                    ad: read.ad(),
                },
                now,
            );

            self.matched(&changed);
        }

        Ok(())
    }

    async fn walk(&mut self) -> Result<(), Error> {
        let walked = WalkSite::new(self.site).run(self.catalogue.bodies()).await?;

        if let Some(stated) = walked.stated()
            && walked.ads().len() != stated as usize
        {
            warn!(
                ads = walked.ads().len(),
                stated, "the walk is short of the total carswitch.com states"
            );
        }

        let changed = self.index.apply(Refresh::Walked(walked.ads()), OffsetDateTime::now_utc());

        info!(ads = self.index.len(), "walked");

        self.matched(&changed);

        Ok(())
    }

    async fn deliver(&mut self, delivery: Delivery) -> Result<(), Error> {
        let now = OffsetDateTime::now_utc();
        let orders = delivery
            .orders()
            .iter()
            .filter_map(|order| self.orders.get(order).map(|query| (*order, query.clone())))
            .collect::<Vec<_>>();

        let listing = delivery.ad().listing();
        let delivered = DeliverAd::new(self.site, self.broker, &self.reservations)
            .run(delivery.ad(), &orders, now)
            .await?;

        let changed = self.index.apply(
            Refresh::Read {
                listing,
                ad: delivered.page(),
            },
            now,
        );

        self.matched(&changed);

        if !delivered.orders().is_empty() {
            self.index.delivered(listing, now);

            info!(ads = %listing, orders = delivered.orders().len(), "delivered");
        }

        Ok(())
    }

    fn matched(&mut self, changed: &Changed) {
        let orders = self.active();

        for ad in changed.added().iter().chain(changed.changed()) {
            if let Some(delivery) = MatchOrder::new(&self.index).for_ad(ad, &orders) {
                self.deliveries.push_back(delivery);
            }
        }
    }

    fn active(&self) -> Vec<(OrderId, CarQuery)> {
        self.orders.iter().map(|(order, query)| (*order, query.clone())).collect()
    }
}
