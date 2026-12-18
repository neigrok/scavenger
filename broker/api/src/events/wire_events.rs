use broker_actions::store::EventEncoder;
use broker_domain::event::Event;
use broker_domain::order::OrderState;
use time::OffsetDateTime;

use crate::counterparties::schemas::CounterpartyOut;
use crate::events::schemas::{
    FindingPostedOut, OrderEndedOut, OrderPublishedOut, SlotReleasedOut, SlotsReservedOut,
};
use crate::orders::schemas::OfferOut;
use crate::schedules::schemas::ScheduleOut;

pub struct WireEvents;

impl EventEncoder for WireEvents {
    fn encode(&self, event: &Event, at: OffsetDateTime) -> String {
        let data = match event {
            Event::CounterpartyRegistered(counterparty)
            | Event::CounterpartyUnregistered(counterparty) => {
                serde_json::to_string(&CounterpartyOut::from(counterparty))
            }
            Event::OrderPublished(order) => {
                serde_json::to_string(&OrderPublishedOut::new(order, at))
            }
            Event::OfferAnswered(offer) | Event::OfferLooked(offer) => {
                serde_json::to_string(&OfferOut::new(offer, OrderState::Active))
            }
            Event::OrderEnded(order) => serde_json::to_string(&OrderEndedOut::new(order, at)),
            Event::SlotsReserved(reservation) => {
                serde_json::to_string(&SlotsReservedOut::from(reservation))
            }
            Event::FindingPosted { slot, owner } => {
                serde_json::to_string(&FindingPostedOut::new(slot, owner))
            }
            Event::SlotReleased(slot) => serde_json::to_string(&SlotReleasedOut::from(slot)),
            Event::ScheduleChanged(schedule) => serde_json::to_string(&ScheduleOut::from(schedule)),
        };

        match data {
            Ok(json) => json,
            Err(error) => unreachable!("event data is plain JSON with string keys: {error}"),
        }
    }
}
