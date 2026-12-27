use std::time::Duration;

use async_trait::async_trait;
use counterparty::taking::courier::Courier;
use counterparty::taking::look::{Again, Look, LookError};
use counterparty::taking::open_orders::OpenOrder;
use dubizzle_domain::finds::Finds;
use dubizzle_domain::query::Query;

use crate::markets::tell_market::TellMarket;
use crate::searches::run_searches::RunSearches;
use crate::site::Site;

// what the counterparty does for an order it answered yes: runs its searches while they are hot, or tells it the market
// they list
pub struct LookForOrder<'a> {
    site: &'a dyn Site,
    every: Duration,
}

impl<'a> LookForOrder<'a> {
    pub fn new(site: &'a dyn Site, every: Duration) -> Self {
        Self { site, every }
    }
}

#[async_trait]
impl Look<Query, Finds> for LookForOrder<'_> {
    async fn look(
        &self,
        order: &OpenOrder<Query>,
        finds: &mut Finds,
        courier: &Courier<'_>,
    ) -> Result<Again, LookError> {
        match order.query() {
            Query::Listings {
                searches,
                hot_until,
            } => {
                RunSearches::new(self.site, self.every)
                    .run(order.order(), searches, *hot_until, finds, courier)
                    .await
            }
            Query::Market {
                searches,
                not_checked,
            } => TellMarket::new(self.site).run(order.id(), searches, not_checked, courier).await,
        }
    }
}
