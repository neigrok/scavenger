use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use tokio::sync::Mutex;

use crate::broker::{Broker, BrokerError, OrderId, ReservationId};

// the reservations each order already holds: read from its slots once, then kept while it is active
#[derive(Default)]
pub struct Reservations {
    held: Mutex<BTreeMap<OrderId, BTreeSet<ReservationId>>>,
}

impl Reservations {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn holds(
        &self,
        broker: &dyn Broker,
        order: OrderId,
        reservation: ReservationId,
    ) -> Result<bool, BrokerError> {
        let mut held = self.held.lock().await;

        match held.entry(order) {
            Entry::Occupied(reservations) => Ok(reservations.get().contains(&reservation)),
            Entry::Vacant(reservations) => {
                // a slot still open is a delivery that stopped halfway: it's finished again, not held
                let slots = broker.slots(order).await?;
                let read = slots
                    .iter()
                    .filter(|slot| slot.state().is_closed())
                    .map(|slot| slot.reservation())
                    .collect::<BTreeSet<_>>();
                let holds = read.contains(&reservation);

                reservations.insert(read);

                Ok(holds)
            }
        }
    }

    pub async fn take(&self, order: OrderId, reservation: ReservationId) {
        self.held.lock().await.entry(order).or_default().insert(reservation);
    }

    pub async fn forget(&self, order: OrderId) {
        self.held.lock().await.remove(&order);
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::broker::{Slot, SlotNumber, SlotState};
    use crate::testing::FakeBroker;

    #[tokio::test]
    async fn an_order_s_closed_slots_are_read_once_and_then_kept() {
        let order = OrderId::new(Uuid::from_u128(1));
        let delivered = ReservationId::new(order, "Big sofa");
        let halfway = ReservationId::new(order, "Old lamp");
        let fresh = ReservationId::new(order, "Small table");
        let broker = FakeBroker::new();
        let reservations = Reservations::new();

        broker.slots.lock().await.extend([
            (
                order,
                Slot::new(SlotNumber::new(4), delivered, SlotState::Ready),
            ),
            (
                order,
                Slot::new(SlotNumber::new(5), halfway, SlotState::Open),
            ),
        ]);

        assert!(reservations.holds(&broker, order, delivered).await.unwrap());
        assert!(!reservations.holds(&broker, order, halfway).await.unwrap());
        assert!(!reservations.holds(&broker, order, fresh).await.unwrap());

        reservations.take(order, fresh).await;

        assert!(reservations.holds(&broker, order, fresh).await.unwrap());
        assert_eq!(*broker.slot_reads.lock().await, 1);
    }
}
