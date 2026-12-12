use serde::Serialize;
use time::format_description::BorrowedFormatItem;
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

#[derive(Serialize)]
pub struct PageOut<T> {
    pub items: Vec<T>,
    pub offset: u64,
    pub limit: u64,
    pub events_seq: u64,
}
