use broker_actions::store::EventEncoder;
use broker_domain::event::Event;
use broker_domain::order::OrderState;
use time::OffsetDateTime;

use crate::events::schemas::{
    FindingPostedOut, OrderEndedOut, OrderPublishedOut, SlotReleasedOut, SlotsReservedOut,
};
use crate::finders::schemas::FinderOut;
use crate::orders::schemas::OfferOut;
use crate::schedules::schemas::ScheduleOut;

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
            Event::OfferAnswered(offer) => {
                serde_json::to_string(&OfferOut::new(offer, OrderState::Active))
            }
            Event::OrderEnded(order) => serde_json::to_string(&OrderEndedOut::new(order, at)),
            Event::SlotsReserved(reservation) => {
                serde_json::to_string(&SlotsReservedOut::from(reservation))
            }
            Event::FindingPosted {
                slot,
                seeker,
                series,
            } => serde_json::to_string(&FindingPostedOut::new(slot, seeker, *series)),
            Event::SlotReleased(slot) => serde_json::to_string(&SlotReleasedOut::from(slot)),
            Event::ScheduleChanged(schedule) => serde_json::to_string(&ScheduleOut::from(schedule)),
        };

        match data {
            Ok(json) => json,
            Err(error) => unreachable!("event data is plain JSON with string keys: {error}"),
        }
    }
}
