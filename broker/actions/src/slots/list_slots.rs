use broker_domain::client::ClientId;
use broker_domain::order::OrderId;
use broker_domain::slot::{Slot, SlotState};

use crate::repositories::{Listed, Page, SlotFilter};
use crate::store::{AsOf, Store, StoreError};

pub struct ListSlots<'a> {
    store: &'a dyn Store,
}

impl<'a> ListSlots<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(
        &self,
        order_id: OrderId,
        state: Option<SlotState>,
        holder: Option<ClientId>,
        page: Page,
    ) -> Result<Option<AsOf<Listed<Slot>>>, StoreError> {
        let snapshot = self.store.read().await?;
        let now = snapshot.now();

        let Some(order) = snapshot.orders().find(order_id).await? else {
            return Ok(None);
        };

        let filter = SlotFilter {
            stored_states: state.map(|state| state.stored_states(order.state(now))),
            holder,
        };
        let slots = snapshot.slots().list(order_id, &filter, page).await?;

        let total = slots.total();
        let judged = slots.into_items().into_iter().map(|slot| slot.judged(&order, now)).collect();
        let listed = Listed::new(judged, total);

        Ok(Some(AsOf::new(listed, snapshot.events_seq(), now)))
    }
}
