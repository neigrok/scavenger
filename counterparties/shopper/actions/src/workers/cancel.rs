use counterparty::placing::ids::OrderId as BrokerOrderId;
use counterparty::placing::port::Broker;
use shopper_domain::fact::Fact;
use shopper_domain::search::OrderId;
use shopper_domain::step::Trouble;

use crate::workers::work::broker_trouble;

// closes an order no one needs, so its counterparties drop it; one closed already, or lost with its broker, is as good
pub struct Cancel<'a> {
    broker: &'a dyn Broker,
}

impl<'a> Cancel<'a> {
    pub fn new(broker: &'a dyn Broker) -> Self {
        Self { broker }
    }

    pub async fn run(&self, order: OrderId) -> Result<Fact, Trouble> {
        match self.broker.cancel(BrokerOrderId::new(order.uuid())).await {
            Ok(_) => Ok(Fact::Cancelled(order)),
            Err(error)
                if error.is_refused_as("order_not_active") || error.is_refused_as("not_found") =>
            {
                Ok(Fact::Cancelled(order))
            }
            Err(error) => Err(broker_trouble(error)),
        }
    }
}
