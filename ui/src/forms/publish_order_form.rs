use counterparty::placing::ids::OrderId;
use counterparty::placing::orders::{Content, InvalidContent, NewOrder};
use serde::Deserialize;
use time::macros::format_description;
use time::{OffsetDateTime, PrimitiveDateTime};
use uuid::Uuid;

use crate::forms::answer_kind::AnswerKind;
use crate::forms::quick_duration::QuickDuration;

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
    #[error("Active until: give the time the order ends")]
    NoEnd,
    #[error("Active: pick \"until the time below\" to end at {0}, or clear the time")]
    BothEnds(String),
}

impl PublishFormIn {
    pub fn new(id: OrderId, kind: AnswerKind) -> Self {
        Self {
            id: id.uuid().to_string(),
            content: kind.content().to_string(),
            active_for: QuickDuration::OneHour.value().to_string(),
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
            (active_for, "") => match QuickDuration::parsed(active_for) {
                Some(active_for) => now + active_for.duration(),
                None => return Err(PublishFormError::ActiveFor(active_for.to_string())),
            },
            ("", active_until) => match PrimitiveDateTime::parse(active_until, &format) {
                Ok(active_until) => active_until.assume_utc(),
                Err(_) => return Err(PublishFormError::ActiveUntil(active_until.to_string())),
            },
            (_, active_until) => return Err(PublishFormError::BothEnds(active_until.to_string())),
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
                "Active until: give the time the order ends",
                r#"Active: pick "until the time below" to end at 2026-01-02T18:30, or clear the time"#,
                r#"Active for: "1y" isn't one of the durations offered"#,
                r#"Active until: "tomorrow" isn't a UTC time like 2026-12-31T18:00"#,
                "Content is a JSON array, not an object",
            ]
        );
    }
}
