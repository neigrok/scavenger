use shopper_domain::errand::{Errand, ErrandId};
use shopper_domain::fact::Fact;
use shopper_domain::people::TelegramId;
use time::{Duration, OffsetDateTime};

use crate::errands::take_fact::TakeFact;
use crate::repositories::{Batches, ErrandRepository, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum WatchErrandError {
    #[error("they have no errand {0}")]
    Unknown(ErrandId),
    #[error("errand {0} is a question or was stopped, so there is nothing to watch for")]
    Unwatchable(ErrandId),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// has a person's errand go on looking for so long, or stop looking; for none, what it has stays
pub struct WatchErrand<'a> {
    errands: &'a dyn ErrandRepository,
    batches: &'a dyn Batches,
}

impl<'a> WatchErrand<'a> {
    pub fn new(errands: &'a dyn ErrandRepository, batches: &'a dyn Batches) -> Self {
        Self { errands, batches }
    }

    pub async fn run(
        &self,
        person: TelegramId,
        id: ErrandId,
        watch_for: Option<Duration>,
        now: OffsetDateTime,
    ) -> Result<Errand, WatchErrandError> {
        let Some(errand) = self.errands.find(id).await?.filter(|errand| errand.person() == person)
        else {
            return Err(WatchErrandError::Unknown(id));
        };

        let fact = match watch_for {
            Some(_) if !errand.can_be_watched() => return Err(WatchErrandError::Unwatchable(id)),
            Some(watch_for) => Fact::Watched {
                until: now + watch_for,
            },
            None => Fact::Unwatched,
        };

        let take_fact = TakeFact::new(self.errands, self.batches);
        match take_fact.run(id, &fact, now).await? {
            Some(errand) => Ok(errand),
            None => Err(WatchErrandError::Unknown(id)),
        }
    }
}
