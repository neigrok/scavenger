use finder::broker::{Broker, BrokerError, Order, Seq};

// who the finder is to the broker, and the orders it is still answering
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ours {
    after: Seq,
    offers: Vec<Order>,
}

impl Ours {
    pub fn after(&self) -> Seq {
        self.after
    }

    pub fn offers(&self) -> &[Order] {
        &self.offers
    }
}

pub struct Register<'a> {
    broker: &'a dyn Broker,
}

impl<'a> Register<'a> {
    pub fn new(broker: &'a dyn Broker) -> Self {
        Self { broker }
    }

    pub async fn run(&self) -> Result<Ours, BrokerError> {
        let registered = self.broker.register().await?;
        let mut offers = Vec::new();

        for order in registered.offers() {
            if let Some(order) = self.broker.order(*order).await? {
                offers.push(order);
            }
        }

        Ok(Ours {
            after: registered.after(),
            offers,
        })
    }
}
