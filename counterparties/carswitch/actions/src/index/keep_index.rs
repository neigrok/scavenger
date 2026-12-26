use std::time::Duration;

use carswitch_domain::heat::HeatRules;
use counterparty::taking::broker::{Broker, BrokerError};
use counterparty::taking::open_orders::OpenOrders;
use time::OffsetDateTime;
use tokio::time::{Instant, interval, interval_at};
use tracing::{info, warn};
use used_cars_domain::ad::ListingId;
use used_cars_domain::catalogue::Catalogue;
use used_cars_domain::index::Refresh;
use used_cars_domain::query::CarQuery;

use used_cars_actions::index::SharedIndex;

use crate::index::{CheckLatest, RefreshHotAds, WalkSite};
use used_cars_actions::site::SiteError;

use crate::site::Site;

// how often each way of reading carswitch.com is taken
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Every {
    pub latest: Duration,
    pub hot: Duration,
    pub walk: Duration,
}

// keeps the index true to carswitch.com: walks all of it now and then, checks its latest ads often, and reads again
// the ads the open orders make hot
pub struct KeepIndex<'a> {
    site: &'a dyn Site,
    catalogue: &'a Catalogue,
    index: &'a SharedIndex,
    orders: &'a OpenOrders<CarQuery>,
    rules: HeatRules,
}

impl<'a> KeepIndex<'a> {
    pub fn new(
        site: &'a dyn Site,
        catalogue: &'a Catalogue,
        index: &'a SharedIndex,
        orders: &'a OpenOrders<CarQuery>,
        rules: HeatRules,
    ) -> Self {
        Self {
            site,
            catalogue,
            index,
            orders,
            rules,
        }
    }

    pub async fn walk(&self) -> Result<(), SiteError> {
        let walked = WalkSite::new(self.site).run(self.catalogue.bodies()).await?;

        // the site's total moves while it is walked, so a walk short by a few is whole
        if let Some(stated) = walked.stated()
            && walked.ads().len() * 20 < stated as usize * 19
        {
            warn!(
                ads = walked.ads().len(),
                stated,
                "the walk is short by more than a twentieth of the total carswitch.com states"
            );
        }

        self.index.apply(Refresh::Walked(walked.ads()), OffsetDateTime::now_utc());

        info!(ads = walked.ads().len(), "walked");

        Ok(())
    }

    // a delivery keeps its ad hot for a while, which a counterparty that restarted asks the broker for
    pub async fn recall_deliveries(&self, broker: &dyn Broker) -> Result<(), BrokerError> {
        let Some(window) = self.rules.delivered_window() else {
            return Ok(());
        };

        for finding in broker.findings_since(OffsetDateTime::now_utc() - window).await? {
            let Some(listing) = finding.reference() else {
                continue;
            };

            self.index.delivered(&ListingId::new(listing), finding.closed_at());
        }

        Ok(())
    }

    // goes on from an index that was walked, and never ends
    pub async fn run(&self, every: Every) {
        let mut latest = interval(every.latest);
        let mut hot = interval(every.hot);
        let mut walk = interval_at(Instant::now() + every.walk, every.walk);

        loop {
            tokio::select! {
                _ = latest.tick() => {
                    let index = self.index.snapshot();

                    match CheckLatest::new(self.site).run(&index).await {
                        Ok(found) => {
                            self.index.apply(Refresh::Latest(&found), OffsetDateTime::now_utc());
                        }
                        Err(error) => warn!(%error, "the latest check failed"),
                    }
                }
                _ = hot.tick() => self.refresh_hot().await,
                _ = walk.tick() => {
                    if let Err(error) = self.walk().await {
                        warn!(%error, "the walk failed");
                    }
                }
            }
        }
    }

    async fn refresh_hot(&self) {
        let now = OffsetDateTime::now_utc();
        let index = self.index.snapshot();
        let orders = self.orders.all();
        let queries = orders.iter().map(|open| open.query()).collect::<Vec<_>>();

        let reads = RefreshHotAds::new(self.site, &index, &self.rules).run(&queries, now).await;

        for read in reads {
            self.index.apply(
                Refresh::Read {
                    listing: read.listing(),
                    ad: read.ad(),
                },
                now,
            );
        }
    }
}
