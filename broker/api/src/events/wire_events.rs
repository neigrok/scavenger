use broker_actions::store::EventEncoder;
use broker_domain::event::Event;

use crate::finders::schemas::FinderOut;

pub struct WireEvents;

impl EventEncoder for WireEvents {
    fn encode(&self, event: &Event) -> String {
        let data = match event {
            Event::FinderRegistered(finder) | Event::FinderUnregistered(finder) => {
                serde_json::to_string(&FinderOut::from(finder))
            }
        };

        match data {
            Ok(json) => json,
            Err(error) => unreachable!("event data has only strings, numbers and nulls: {error}"),
        }
    }
}
