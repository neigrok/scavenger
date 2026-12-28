use counterparty::placing::port::Broker;
use time::OffsetDateTime;

use crate::actions::sync_order::SyncOrder;
use crate::domain::numbers::OrderNumber;
use crate::domain::order::Order;
use crate::error::Error;
use crate::store::database::Database;

// ends an order early; one that has ended already is left as it is
pub struct CancelOrder<'a> {
    broker: &'a dyn Broker,
    database: &'a Database,
}

impl<'a> CancelOrder<'a> {
    pub fn new(broker: &'a dyn Broker, database: &'a Database) -> Self {
        Self { broker, database }
    }

    pub async fn run(&self, number: OrderNumber, now: OffsetDateTime) -> Result<Order, Error> {
        let Some(order) = self.database.orders().find(number).await? else {
            return Err(Error::UnknownOrder(number));
        };

        if order.is_open() {
            match self.broker.cancel(order.id()).await {
                Ok(_) => {}
                Err(error)
                    if error.is_refused_as("order_not_active")
                        || error.is_refused_as("not_found") => {}
                Err(error) => return Err(Error::Broker(error)),
            }
        }

        SyncOrder::new(self.broker, self.database).run(number, now).await
    }
}
