use time::OffsetDateTime;

use crate::people::TelegramId;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    person: TelegramId,
    text: String,
    noted_at: OffsetDateTime,
}

impl Fact {
    pub fn new(person: TelegramId, text: &str, noted_at: OffsetDateTime) -> Self {
        Self {
            person,
            text: text.to_owned(),
            noted_at,
        }
    }

    pub fn person(&self) -> TelegramId {
        self.person
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn noted_at(&self) -> OffsetDateTime {
        self.noted_at
    }
}
