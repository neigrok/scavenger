use broker_actions::store::AsOf;
use broker_domain::cron::Cron;
use broker_domain::event::Seq;
use broker_domain::order::OrderId;
use broker_domain::schedule::{Schedule, ScheduleId, ScheduleState, ScheduleTerms};
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use uuid::Uuid;

use crate::api_error::{ApiError, ErrorCode};
use crate::content::{content_out, read_content};
use crate::orders::schemas::parsed_order_id;
use crate::wire::{ClientIdIn, parsed_duration, wire_duration, wire_time};

pub fn parsed_schedule_id(text: &str) -> Option<ScheduleId> {
    Uuid::parse_str(text).ok().map(ScheduleId::new)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScheduleIn {
    template: Box<RawValue>,
    cron: String,
    active_for: String,
    #[serde(default, rename = "id")]
    _id: Option<IgnoredAny>,
    #[serde(default, rename = "seeker")]
    _seeker: Option<IgnoredAny>,
    #[serde(default, rename = "state")]
    _state: Option<IgnoredAny>,
    #[serde(default, rename = "current_order")]
    _current_order: Option<IgnoredAny>,
    #[serde(default, rename = "last_error")]
    _last_error: Option<IgnoredAny>,
}

impl ScheduleIn {
    pub fn terms(&self) -> Result<ScheduleTerms, ApiError> {
        let template = read_content("template", &self.template)?;
        let cron = Cron::parse(&self.cron)
            .map_err(|error| ApiError::new(ErrorCode::Invalid, error.to_string()))?;
        let Some(active_for) = parsed_duration(&self.active_for) else {
            return Err(ApiError::new(
                ErrorCode::Invalid,
                format!(
                    "active_for must be a duration in days, hours, minutes and seconds, like PT3H or P1D, not {:?}",
                    self.active_for
                ),
            ));
        };

        Ok(ScheduleTerms::new(template, cron, active_for))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunIn {
    order: String,
}

impl RunIn {
    pub fn order(&self) -> Result<OrderId, ApiError> {
        let Some(order) = parsed_order_id(&self.order) else {
            return Err(ApiError::new(
                ErrorCode::Invalid,
                format!("order must be a UUID, not {:?}", self.order),
            ));
        };

        Ok(order)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScheduleStateIn {
    Running,
    Paused,
    Ended,
}

impl From<ScheduleStateIn> for ScheduleState {
    fn from(state: ScheduleStateIn) -> Self {
        match state {
            ScheduleStateIn::Running => ScheduleState::Running,
            ScheduleStateIn::Paused => ScheduleState::Paused,
            ScheduleStateIn::Ended => ScheduleState::Ended,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SchedulesQueryIn {
    pub state: Option<ScheduleStateIn>,
    pub seeker: Option<ClientIdIn>,
    pub offset: Option<u64>,
    pub limit: Option<u64>,
}

#[derive(Serialize)]
pub struct ScheduleOut {
    id: String,
    seeker: String,
    template: Box<RawValue>,
    cron: String,
    active_for: String,
    state: &'static str,
    current_order: Option<String>,
    next_fire_at: Option<String>,
    last_error: Option<String>,
}

impl From<&Schedule> for ScheduleOut {
    fn from(schedule: &Schedule) -> Self {
        let terms = schedule.terms();

        Self {
            id: schedule.id().value().to_string(),
            seeker: schedule.seeker().as_str().to_string(),
            template: content_out(terms.template()),
            cron: terms.cron().text().to_string(),
            active_for: wire_duration(terms.active_for()),
            state: schedule.state().name(),
            current_order: schedule.current_order().map(|order_id| order_id.value().to_string()),
            next_fire_at: schedule.next_fire().at().map(wire_time),
            last_error: schedule.last_error().map(str::to_string),
        }
    }
}

#[derive(Serialize)]
pub struct ScheduleAsOfOut {
    schedule: ScheduleOut,
    events_seq: u64,
}

impl ScheduleAsOfOut {
    pub fn new(schedule: &Schedule, events_seq: Seq) -> Self {
        Self {
            schedule: ScheduleOut::from(schedule),
            events_seq: events_seq.value(),
        }
    }
}

impl From<AsOf<Schedule>> for ScheduleAsOfOut {
    fn from(schedule: AsOf<Schedule>) -> Self {
        ScheduleAsOfOut::new(schedule.value(), schedule.events_seq())
    }
}
