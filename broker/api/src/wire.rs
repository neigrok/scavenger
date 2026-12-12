use broker_domain::client::{ClientId, MalformedClientId};
use serde::{Deserialize, Serialize};
use time::format_description::BorrowedFormatItem;
use time::format_description::well_known::Rfc3339;
use time::macros::format_description;
use time::{OffsetDateTime, UtcOffset};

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
    pub events_seq: u64,
}
