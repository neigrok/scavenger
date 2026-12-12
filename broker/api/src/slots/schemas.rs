use broker_domain::event::Seq;
use broker_domain::order::{Reservation, ReservationId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::api_error::{ApiError, ErrorCode};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReservationIn {
    id: String,
    count: u32,
}

impl ReservationIn {
    pub fn id(&self) -> Result<ReservationId, ApiError> {
        let Ok(id) = Uuid::parse_str(&self.id) else {
            return Err(ApiError::new(
                ErrorCode::Invalid,
                format!("id must be a UUID, not {:?}", self.id),
            ));
        };

        Ok(ReservationId::new(id))
    }

    pub fn count(&self) -> u32 {
        self.count
    }
}

#[derive(Serialize)]
pub struct NumbersAsOfOut {
    numbers: Vec<u64>,
    events_seq: u64,
}

impl NumbersAsOfOut {
    pub fn new(reservation: &Reservation, events_seq: Seq) -> Self {
        Self {
            numbers: reservation.numbers().iter().map(|n| n.value()).collect(),
            events_seq: events_seq.value(),
        }
    }
}
