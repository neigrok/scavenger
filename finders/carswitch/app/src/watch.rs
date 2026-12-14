use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use carswitch_actions::catalogue::ReadCatalogue;
use carswitch_actions::deliveries::DeliverAd;
use carswitch_actions::index::{CheckLatest, RefreshHotAds, WalkSite};
use carswitch_actions::orders::{Delivery, JudgeOrder, MatchOrder};
use carswitch_domain::ad::ListingId;
use carswitch_domain::catalogue::Catalogue;
use carswitch_domain::heat::HeatRules;
use carswitch_domain::index::{Changed, Index, Refresh};
use carswitch_domain::query::CarQuery;
use carswitch_reader::LlmOrderReader;
use carswitch_site::Site;
use carswitch_store::Store;
use finder::api::{Api, Config as BrokerConfig};
use finder::broker::{Broker, OrderId};
use finder::follower::{Followed, Follower};
use finder::open_orders::OpenOrders;
use finder::orders::follow_orders::FollowOrders;
use finder::reservations::Reservations;
use llm::claude::{Claude, Config as LlmConfig};
use llm::remembering::Remembering;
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
    let remembered_answers = store.remembered_answers(&claude.model_and_effort());
    let model = Remembering::new(Box::new(claude), Box::new(remembered_answers));

    let reader = LlmOrderReader::new(&model);
    let catalogue = ReadCatalogue::new(&site).run().await?;

    let mut watch = Watch {
        broker: &*broker,
        site: &site,
        judge: JudgeOrder::new(&reader, &catalogue),
        answers: &store,
        catalogue: &catalogue,
        index: Index::new(),
        orders: OpenOrders::new(),
        deliveries: VecDeque::new(),
        reservations: Reservations::new(),
        rules: HeatRules::default(),
    };

    watch.start().await?;

    let (followed, inbox) = mpsc::channel(64);
    tokio::spawn(Follower::new(Arc::clone(&broker)).run(followed));

    watch.keep(inbox, settings).await
}

struct Watch<'a> {
    broker: &'a dyn Broker,
    site: &'a Site,
    judge: JudgeOrder<'a>,
    answers: &'a Store,
    catalogue: &'a Catalogue,
    index: Index,
    orders: OpenOrders<CarQuery>,
    deliveries: VecDeque<Delivery>,
    reservations: Reservations,
    rules: HeatRules,
}

impl<'a> Watch<'a> {
    async fn start(&mut self) -> Result<(), Error> {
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

        Ok(())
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
                    let Some(followed) = followed else {
                        return Ok(());
                    };

                    self.follow(followed).await;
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

    async fn follow(&mut self, followed: Followed) {
        let opened = FollowOrders::new(self.broker, &self.judge, self.answers, &self.reservations)
            .run(&mut self.orders, followed)
            .await;

        self.opened(&opened);
    }

    async fn retry(&mut self) {
        let opened = FollowOrders::new(self.broker, &self.judge, self.answers, &self.reservations)
            .retry(&mut self.orders, OffsetDateTime::now_utc())
            .await;

        self.opened(&opened);
    }

    // an order just answered yes is handed what the index already has for it
    fn opened(&mut self, opened: &[OrderId]) {
        for order in opened {
            let Some(open) = self.orders.get(*order) else {
                continue;
            };

            self.deliveries.extend(MatchOrder::new(&self.index).for_order(*order, open.query()));
        }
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
            .filter_map(|order| self.orders.get(*order).map(|open| (*order, open.query().clone())))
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
        self.orders.all().map(|open| (open.id(), open.query().clone())).collect()
    }
}
