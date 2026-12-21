use shopper_domain::batch::{Batch, Write};
use shopper_domain::people::TelegramId;

use crate::repositories::{Batches, StoreError};

pub struct Forget<'a> {
    batches: &'a dyn Batches,
}

impl<'a> Forget<'a> {
    pub fn new(batches: &'a dyn Batches) -> Self {
        Self { batches }
    }

    pub async fn run(&self, person: TelegramId, text: &str) -> Result<(), StoreError> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(());
        }

        let mut batch = Batch::new();
        batch.write(Write::ForgottenFact {
            person,
            text: text.to_owned(),
        });
        self.batches
            .commit(&batch)
            .await
            .map_err(|error| StoreError::new("forget a fact", &error.to_string()))?;

        Ok(())
    }
}
