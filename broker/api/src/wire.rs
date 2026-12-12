use broker_domain::client::{ClientId, MalformedClientId};
use serde::{Deserialize, Serialize};
use time::format_description::BorrowedFormatItem;
use time::format_description::well_known::Rfc3339;
use time::macros::format_description;
use time::{Duration, OffsetDateTime, UtcOffset};
use uuid::Uuid;

const TIME: &[BorrowedFormatItem<'static>] =
    format_description!("[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z");

pub fn wire_time(time: OffsetDateTime) -> String {
    match time.to_offset(UtcOffset::UTC).format(TIME) {
        Ok(text) => text,
        Err(error) => {
            unreachable!("every OffsetDateTime has the parts of the wire format: {error}")
        }
    }
}

pub fn parsed_time(text: &str) -> Option<OffsetDateTime> {
    let time = OffsetDateTime::parse(text, &Rfc3339).ok()?;
    let utc = time.checked_to_offset(UtcOffset::UTC)?;

    utc.replace_millisecond(utc.millisecond()).ok()
}

pub fn wire_duration(duration: Duration) -> String {
    let seconds = duration.whole_seconds();
    let days = seconds / 86_400;
    let clock: String = [
        (seconds / 3600 % 24, 'H'),
        (seconds / 60 % 60, 'M'),
        (seconds % 60, 'S'),
    ]
    .into_iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, unit)| format!("{count}{unit}"))
    .collect();

    match (days, clock.is_empty()) {
        (0, true) => "PT0S".to_string(),
        (0, false) => format!("PT{clock}"),
        (_, true) => format!("P{days}D"),
        (_, false) => format!("P{days}DT{clock}"),
    }
}

pub fn parsed_duration(text: &str) -> Option<Duration> {
    let rest = text.strip_prefix('P')?;
    let (days, clock) = match rest.split_once('T') {
        Some((_, "")) => return None,
        Some((days, clock)) => (days, clock),
        None => (rest, ""),
    };

    let mut seconds = 0i64;
    let mut components = 0;
    for (part, units) in [
        (days, &[('D', 86_400)][..]),
        (clock, &[('H', 3600), ('M', 60), ('S', 1)][..]),
    ] {
        let mut left = part;
        for &(unit, unit_seconds) in units {
            let Some((count, after)) = left.split_once(unit) else {
                continue;
            };
            if count.is_empty() || !count.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }

            let counted = count.parse::<i64>().ok()?.checked_mul(unit_seconds)?;
            seconds = seconds.checked_add(counted)?;
            components += 1;
            left = after;
        }

        if !left.is_empty() {
            return None;
        }
    }

    if components == 0 {
        return None;
    }

    Some(Duration::seconds(seconds))
}

#[derive(Clone, Deserialize)]
#[serde(try_from = "String")]
pub struct TextIn(String);

#[derive(Debug, thiserror::Error)]
#[error("a string can't hold the NUL character (\\u0000)")]
pub struct NulInText;

impl TextIn {
    pub fn into_string(self) -> String {
        self.0
    }
}

impl TryFrom<String> for TextIn {
    type Error = NulInText;

    fn try_from(text: String) -> Result<Self, NulInText> {
        if text.contains('\0') {
            return Err(NulInText);
        }

        Ok(Self(text))
    }
}

#[derive(Deserialize)]
#[serde(try_from = "String")]
pub struct IdIn(Uuid);

#[derive(Debug, thiserror::Error)]
#[error("an id is a UUID, not {0:?}")]
pub struct MalformedId(String);

impl IdIn {
    pub fn into_uuid(self) -> Uuid {
        self.0
    }
}

impl TryFrom<String> for IdIn {
    type Error = MalformedId;

    fn try_from(id: String) -> Result<Self, MalformedId> {
        match Uuid::parse_str(&id) {
            Ok(uuid) => Ok(Self(uuid)),
            Err(_) => Err(MalformedId(id)),
        }
    }
}

#[derive(Deserialize)]
#[serde(try_from = "String")]
pub struct ClientIdIn(ClientId);

impl ClientIdIn {
    pub fn into_client_id(self) -> ClientId {
        self.0
    }
}

impl TryFrom<String> for ClientIdIn {
    type Error = MalformedClientId;

    fn try_from(id: String) -> Result<Self, MalformedClientId> {
        ClientId::parse(&id).map(Self)
    }
}

#[derive(Serialize)]
pub struct PageOut<T> {
    pub items: Vec<T>,
    pub offset: u64,
    pub limit: u64,
    pub total: u64,
    pub events_seq: u64,
}

#[cfg(test)]
mod tests {
    use time::Duration;

    use super::{parsed_duration, wire_duration};

    #[test]
    fn a_duration_reads_in_days_hours_minutes_and_seconds_and_is_written_in_its_shortest_form() {
        let texts = [
            "PT3H",
            "PT180M",
            "P1DT2H30M5S",
            "PT0S",
            "P1W",
            "P1M",
            "PT1.5S",
            "PT",
            "P1DT",
            "PT5S1M",
        ];

        let read = texts.map(parsed_duration);
        let written = read.map(|duration| duration.map(wire_duration));

        assert_eq!(
            read,
            [
                Some(Duration::hours(3)),
                Some(Duration::hours(3)),
                Some(Duration::seconds(95_405)),
                Some(Duration::ZERO),
                None,
                None,
                None,
                None,
                None,
                None,
            ]
        );
        assert_eq!(
            written,
            [
                Some("PT3H".to_string()),
                Some("PT3H".to_string()),
                Some("P1DT2H30M5S".to_string()),
                Some("PT0S".to_string()),
                None,
                None,
                None,
                None,
                None,
                None,
            ]
        );
    }
}
