use shopper_domain::errand::{Errand, ErrandId};
use shopper_domain::fact::Fact;
use shopper_domain::people::TelegramId;
use time::OffsetDateTime;

use crate::errands::take_fact::TakeFact;
use crate::repositories::{Batches, ErrandRepository, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum StopErrandError {
    #[error("they have no errand {0}")]
    Unknown(ErrandId),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// stops a person's errand, with everything it has underway; one that has ended stays as it ended
pub struct StopErrand<'a> {
    errands: &'a dyn ErrandRepository,
    batches: &'a dyn Batches,
}

impl<'a> StopErrand<'a> {
    pub fn new(errands: &'a dyn ErrandRepository, batches: &'a dyn Batches) -> Self {
        Self { errands, batches }
    }

    pub async fn run(
        &self,
        person: TelegramId,
        id: ErrandId,
        now: OffsetDateTime,
    ) -> Result<Errand, StopErrandError> {
        let errand = self.errands.find(id).await?;
        if errand.is_none_or(|errand| errand.person() != person) {
            return Err(StopErrandError::Unknown(id));
        }

        let take_fact = TakeFact::new(self.errands, self.batches);
        match take_fact.run(id, &Fact::Stopped, now).await? {
            Some(stopped) => Ok(stopped),
            None => Err(StopErrandError::Unknown(id)),
        }
    }
}
