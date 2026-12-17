use std::collections::HashMap;

use seeker::finders::FinderState;
use seeker::ids::OrderId as BrokerOrderId;
use seeker::orders::{Content, NewOrder};
use seeker::port::{Broker, Window};
use shopper_domain::errand::Errand;
use shopper_domain::fact::Fact;
use shopper_domain::search::{FinderId, OrderId};
use shopper_domain::step::Trouble;
use time::Duration;

use crate::workers::work::broker_trouble;

// publishes the order that looks for a want, and brings whom it was offered to
pub struct Ask<'a> {
    broker: &'a dyn Broker,
}

impl<'a> Ask<'a> {
    // an errand is over long before: it cancels its orders itself, and this ends the ones it couldn't
    const ACTIVE_FOR: Duration = Duration::minutes(15);

    pub fn new(broker: &'a dyn Broker) -> Self {
        Self { broker }
    }

    pub async fn run(&self, errand: &Errand, order: OrderId) -> Result<Fact, Trouble> {
        let lasting = |reason: String| Trouble::Lasting { reason };

        let search = errand.searches().iter().find(|search| search.order() == order);
        let Some(search) = search else {
            return Err(lasting(format!(
                "its errand knows no order {}",
                order.uuid()
            )));
        };
        let want = errand
            .goal()
            .find_want(search.want())
            .map_err(|error| lasting(format!("its want is gone: {error}")))?;
        let content = Content::typed(want.terms().json().to_owned())
            .map_err(|error| lasting(format!("its terms can't be sent: {error}")))?;

        // the same order however often it is sent, so asking twice is asking once
        let active_until = search.placed_at() + Self::ACTIVE_FOR;
        let published = self
            .broker
            .publish(&NewOrder::new(
                BrokerOrderId::new(order.uuid()),
                active_until,
                content,
            ))
            .await
            .map_err(broker_trouble)?;

        let finders = self
            .broker
            .finders(Some(FinderState::Registered), Window::new(0, 100))
            .await
            .map_err(broker_trouble)?;
        let titles = finders
            .items()
            .iter()
            .map(|finder| (finder.id().as_str(), finder.title()))
            .collect::<HashMap<_, _>>();
        let offered = published.offers().iter().map(|offer| {
            let finder = offer.finder().as_str();
            let title = titles.get(finder).copied().unwrap_or(finder);

            (FinderId::new(finder), title.to_owned())
        });

        Ok(Fact::Asked {
            order,
            finders: offered.collect(),
        })
    }
}
