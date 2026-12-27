use broker_actions::repositories::FindingFilter;
use broker_domain::blob::Fingerprint;
use broker_domain::order::{OrderId, ReservationId};
use broker_domain::schedule::ScheduleId;
use serde::Deserialize;
use time::OffsetDateTime;

use crate::api_error::ApiError;
use crate::slots::schemas::{parsed_fingerprint, parsed_observed_at, parsed_reservation_id};
use crate::wire::{ClientIdIn, IdIn, TextIn};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FindingsQueryIn {
    pub order: Option<IdIn>,
    pub series: Option<IdIn>,
    pub counterparty: Option<ClientIdIn>,
    #[serde(rename = "ref")]
    pub reference: Option<TextIn>,
    pub offset: Option<u64>,
    pub limit: Option<u64>,
}

impl FindingsQueryIn {
    pub fn filter(self) -> FindingFilter {
        FindingFilter {
            order_id: self.order.map(|order| OrderId::new(order.into_uuid())),
            series: self.series.map(|series| ScheduleId::new(series.into_uuid())),
            counterparty: self.counterparty.map(ClientIdIn::into_client_id),
            reference: self.reference.map(TextIn::into_string),
        }
    }
}

// a finding posted before, seen again as it was
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepeatIn {
    id: String,
    fingerprint: String,
    observed_at: String,
}

impl RepeatIn {
    pub fn id(&self) -> Result<ReservationId, ApiError> {
        parsed_reservation_id(&self.id)
    }

    pub fn fingerprint(&self) -> Result<Fingerprint, ApiError> {
        parsed_fingerprint(&self.fingerprint)
    }

    pub fn observed_at(&self) -> Result<OffsetDateTime, ApiError> {
        parsed_observed_at(&self.observed_at)
    }
}
