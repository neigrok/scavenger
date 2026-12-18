use counterparty::placing::ids::OrderId;
use counterparty::placing::orders::NewOrder;
use counterparty::placing::port::{Broker, BrokerError};

use crate::new_ids::NewIds;

pub enum Publishing {
    Published(OrderId),
    IdTaken {
        conflict: BrokerError,
        next_id: OrderId,
    },
    Failed(BrokerError),
}

pub struct PublishOrder<'a> {
    broker: &'a dyn Broker,
    new_ids: &'a dyn NewIds,
}

impl<'a> PublishOrder<'a> {
    pub fn new(broker: &'a dyn Broker, new_ids: &'a dyn NewIds) -> Self {
        Self { broker, new_ids }
    }

    pub async fn run(&self, order: &NewOrder) -> Publishing {
        let conflict = match self.broker.publish(order).await {
            Ok(published) => return Publishing::Published(published.order().id()),
            Err(error) if error.is_refused_as("id_conflict") => error,
            Err(error) => return Publishing::Failed(error),
        };

        let existing = match self.broker.order(order.id()).await {
            Ok(existing) => existing,
            Err(error) => return Publishing::Failed(error),
        };
        if existing.order().is_published_from(order, self.broker.connection().client()) {
            return Publishing::Published(order.id());
        }

        Publishing::IdTaken {
            conflict,
            next_id: self.new_ids.order_id(),
        }
    }
}
