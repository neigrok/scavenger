use shopper_domain::fact::Fact;
use time::OffsetDateTime;

use crate::errands::take_fact::TakeFact;
use crate::repositories::{Batches, ErrandRepository, StoreError};

// tells the errands that wait on the clock that their time has come, and says when the next one's will
pub struct WakeErrands<'a> {
    errands: &'a dyn ErrandRepository,
    take_fact: TakeFact<'a>,
}

impl<'a> WakeErrands<'a> {
    pub fn new(errands: &'a dyn ErrandRepository, batches: &'a dyn Batches) -> Self {
        Self {
            errands,
            take_fact: TakeFact::new(errands, batches),
        }
    }

    pub async fn run(&self, now: OffsetDateTime) -> Result<Option<OffsetDateTime>, StoreError> {
        for errand in self.errands.waking(now).await? {
            self.take_fact.run(errand, &Fact::TimePassed, now).await?;
        }

        self.errands.next_waking().await
    }
}
