use broker_actions::events::read_events::LogPage;
use broker_actions::repositories::StoredEvent;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

use crate::api_error::{ApiError, ErrorCode};
use crate::wire::wire_time;

#[derive(Deserialize)]
pub struct EventsQueryIn {
    pub after: Option<u64>,
    pub types: Option<String>,
    pub log_id: Option<String>,
    pub limit: Option<u64>,
}

#[derive(Serialize)]
pub struct EventOut {
    seq: u64,
    #[serde(rename = "type")]
    kind: &'static str,
    at: String,
    data: Box<RawValue>,
}

impl TryFrom<&StoredEvent> for EventOut {
    type Error = ApiError;

    fn try_from(event: &StoredEvent) -> Result<Self, ApiError> {
        let data = RawValue::from_string(event.data().to_string()).map_err(|error| {
            tracing::error!(seq = event.seq().value(), %error, "a stored event isn't JSON");
            ApiError::new(
                ErrorCode::Internal,
                format!("event {} is unreadable", event.seq().value()),
            )
        })?;

        Ok(Self {
            seq: event.seq().value(),
            kind: event.kind().name(),
            at: wire_time(event.at()),
            data,
        })
    }
}

#[derive(Serialize)]
pub struct EventsOut {
    events: Vec<EventOut>,
    next_after: u64,
    log_id: String,
}

impl TryFrom<LogPage> for EventsOut {
    type Error = ApiError;

    fn try_from(page: LogPage) -> Result<Self, ApiError> {
        let events = page.events.iter().map(EventOut::try_from).collect::<Result<_, _>>()?;

        Ok(Self {
            events,
            next_after: page.next_after.value(),
            log_id: page.log_id.value().to_string(),
        })
    }
}
