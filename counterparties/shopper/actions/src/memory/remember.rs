use shopper_domain::batch::{Batch, Write};
use shopper_domain::memory::Fact;
use shopper_domain::people::TelegramId;
use time::OffsetDateTime;

use crate::repositories::{Batches, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum RememberError {
    #[error("a fact can't be blank")]
    Blank,
    #[error(transparent)]
    Store(#[from] StoreError),
}

pub struct Remember<'a> {
    batches: &'a dyn Batches,
}

impl<'a> Remember<'a> {
    pub fn new(batches: &'a dyn Batches) -> Self {
        Self { batches }
    }

    pub async fn run(
        &self,
        person: TelegramId,
        text: &str,
        noted_at: OffsetDateTime,
    ) -> Result<Fact, RememberError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(RememberError::Blank);
        }

        let fact = Fact::new(person, text, noted_at);
        let mut batch = Batch::new();
        batch.write(Write::RememberedFact(fact.clone()));
        self.batches
            .commit(&batch)
            .await
            .map_err(|error| StoreError::new("remember a fact", &error.to_string()))?;

        Ok(fact)
    }
}
