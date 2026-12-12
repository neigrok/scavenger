use serde::Deserialize;
use time::macros::format_description;
use time::{Duration, OffsetDateTime, PrimitiveDateTime};
use uuid::Uuid;

use crate::broker::ids::OrderId;
use crate::broker::orders::{Content, InvalidContent, NewOrder};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveFor {
    TenMinutes,
    OneHour,
    OneDay,
    OneWeek,
}

impl ActiveFor {
    pub fn all() -> [ActiveFor; 4] {
        [
            ActiveFor::TenMinutes,
            ActiveFor::OneHour,
            ActiveFor::OneDay,
            ActiveFor::OneWeek,
        ]
    }

    pub fn parsed(value: &str) -> Option<ActiveFor> {
        Self::all().into_iter().find(|active_for| active_for.value() == value)
    }

    pub fn value(self) -> &'static str {
        match self {
            ActiveFor::TenMinutes => "10m",
            ActiveFor::OneHour => "1h",
            ActiveFor::OneDay => "1d",
            ActiveFor::OneWeek => "7d",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ActiveFor::TenMinutes => "10 minutes",
            ActiveFor::OneHour => "1 hour",
            ActiveFor::OneDay => "1 day",
            ActiveFor::OneWeek => "7 days",
        }
    }

    pub fn duration(self) -> Duration {
        match self {
            ActiveFor::TenMinutes => Duration::minutes(10),
            ActiveFor::OneHour => Duration::hours(1),
            ActiveFor::OneDay => Duration::days(1),
            ActiveFor::OneWeek => Duration::days(7),
        }
    }
}

#[derive(Deserialize)]
pub struct PublishFormIn {
    pub id: String,
    pub content: String,
    #[serde(default)]
    pub active_for: String,
    #[serde(default)]
    pub active_until: String,
}

#[derive(Debug, thiserror::Error)]
pub enum PublishFormError {
    #[error("The form's order id {0:?} isn't an order id: open the form again")]
    Id(String),
    #[error("Content {0}")]
    Content(#[from] InvalidContent),
    #[error("Active for: {0:?} isn't one of the durations offered")]
    ActiveFor(String),
    #[error("Active until: {0:?} isn't a UTC time like 2026-12-31T18:00")]
    ActiveUntil(String),
    #[error("Active: pick a duration or a time")]
    NoEnd,
    #[error("Active: pick a duration or a time, not both")]
    BothEnds,
}

impl PublishFormIn {
    pub fn new(id: OrderId) -> Self {
        Self {
            id: id.uuid().to_string(),
            content: "{\"want\": \"\"}".to_string(),
            active_for: ActiveFor::OneHour.value().to_string(),
            active_until: String::new(),
        }
    }

    pub fn with_id(self, id: OrderId) -> Self {
        Self {
            id: id.uuid().to_string(),
            ..self
        }
    }

    pub fn new_order(&self, now: OffsetDateTime) -> Result<NewOrder, PublishFormError> {
        let Ok(id) = Uuid::parse_str(&self.id) else {
            return Err(PublishFormError::Id(self.id.clone()));
        };
        let content = Content::typed(self.content.clone())?;

        let format =
            format_description!("[year]-[month]-[day]T[hour]:[minute][optional [:[second]]]");
        let active_until = match (self.active_for.trim(), self.active_until.trim()) {
            ("", "") => return Err(PublishFormError::NoEnd),
            (active_for, "") => match ActiveFor::parsed(active_for) {
                Some(active_for) => now + active_for.duration(),
                None => return Err(PublishFormError::ActiveFor(active_for.to_string())),
            },
            ("", active_until) => match PrimitiveDateTime::parse(active_until, &format) {
                Ok(active_until) => active_until.assume_utc(),
                Err(_) => return Err(PublishFormError::ActiveUntil(active_until.to_string())),
            },
            (_, _) => return Err(PublishFormError::BothEnds),
        };

        Ok(NewOrder::new(OrderId::new(id), active_until, content))
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    #[test]
    fn a_form_becomes_an_order_ending_after_a_duration_or_at_a_time_or_names_what_is_wrong() {
        let now = datetime!(2026-01-01 10:00 UTC);
        let form = |active_for: &str, active_until: &str, content: &str| PublishFormIn {
            id: "55555555-5555-5555-5555-555555555555".to_string(),
            content: content.to_string(),
            active_for: active_for.to_string(),
            active_until: active_until.to_string(),
        };
        let red_bicycle = r#"{"want": "Red bicycle"}"#;

        let read = [
            form("1h", "", red_bicycle),
            form("", "2026-01-02T18:30", red_bicycle),
            form("", "", red_bicycle),
            form("1h", "2026-01-02T18:30", red_bicycle),
            form("1y", "", red_bicycle),
            form("", "tomorrow", red_bicycle),
            form("1h", "", "[]"),
        ]
        .map(|form| match form.new_order(now) {
            Ok(order) => format!(
                "{} until {}: {}",
                order.id().uuid(),
                order.active_until(),
                order.content().text()
            ),
            Err(error) => error.to_string(),
        });

        assert_eq!(
            read,
            [
                r#"55555555-5555-5555-5555-555555555555 until 2026-01-01 11:00:00.0 +00:00:00: {"want": "Red bicycle"}"#,
                r#"55555555-5555-5555-5555-555555555555 until 2026-01-02 18:30:00.0 +00:00:00: {"want": "Red bicycle"}"#,
                "Active: pick a duration or a time",
                "Active: pick a duration or a time, not both",
                r#"Active for: "1y" isn't one of the durations offered"#,
                r#"Active until: "tomorrow" isn't a UTC time like 2026-12-31T18:00"#,
                "Content is a JSON array, not an object",
            ]
        );
    }
}
