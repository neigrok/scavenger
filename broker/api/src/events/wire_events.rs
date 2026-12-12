use broker_actions::store::EventEncoder;
use broker_domain::event::Event;
use time::OffsetDateTime;

use crate::events::schemas::{OrderEndedOut, OrderPublishedOut};
use crate::finders::schemas::FinderOut;
use crate::orders::schemas::OfferOut;

pub struct WireEvents;

impl EventEncoder for WireEvents {
    fn encode(&self, event: &Event, at: OffsetDateTime) -> String {
        let data = match event {
            Event::FinderRegistered(finder) | Event::FinderUnregistered(finder) => {
                serde_json::to_string(&FinderOut::from(finder))
            }
            Event::OrderPublished(order) => {
                serde_json::to_string(&OrderPublishedOut::new(order, at))
            }
            Event::OfferAnswered(offer) => serde_json::to_string(&OfferOut::from(offer)),
            Event::OrderEnded(order) => serde_json::to_string(&OrderEndedOut::new(order, at)),
        };

        match data {
            Ok(json) => json,
            Err(error) => unreachable!("event data is plain JSON with string keys: {error}"),
        }
    }
}
