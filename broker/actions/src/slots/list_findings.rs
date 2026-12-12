use broker_domain::client::ClientId;
use broker_domain::order::OrderId;
use broker_domain::schedule::ScheduleId;
use broker_domain::slot::Slot;

use crate::repositories::{FindingFilter, Page};
use crate::store::{AsOf, Store, StoreError};

pub struct ListFindings<'a> {
    store: &'a dyn Store,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WantedFindings {
    pub order_id: Option<OrderId>,
    pub series: Option<ScheduleId>,
    pub finder: Option<ClientId>,
    pub reference: Option<String>,
}

impl<'a> ListFindings<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(
        &self,
        wanted: WantedFindings,
        page: Page,
    ) -> Result<AsOf<Vec<Slot>>, StoreError> {
        let snapshot = self.store.read().await?;

        let series_orders = match wanted.series {
            Some(series) => Some(snapshot.orders().list_ids_in_series(series).await?),
            None => None,
        };
        let filter = FindingFilter {
            order_id: wanted.order_id,
            series_orders,
            finder: wanted.finder,
            reference: wanted.reference,
        };
        let findings = snapshot.slots().list_findings(&filter, page).await?;

        Ok(AsOf::new(findings, snapshot.events_seq(), snapshot.now()))
    }
}
