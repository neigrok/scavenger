use std::time::Duration;

use maintenance_domain::ids::ClientId;
use maintenance_domain::said::Said;
use tokio::sync::Notify;
use tokio::time::Instant;

use crate::repositories::{Page, SaidRepository, StoreError};

// what the operator said to a client and it hasn't read, oldest first; when there is nothing, it is waited for a while
pub struct ReadSaid<'a> {
    said: &'a dyn SaidRepository,
    bell: &'a Notify,
}

impl<'a> ReadSaid<'a> {
    // the bell rings whenever something is said
    pub fn new(said: &'a dyn SaidRepository, bell: &'a Notify) -> Self {
        Self { said, bell }
    }

    pub async fn run(
        &self,
        client: &ClientId,
        page: Page,
        wait: Duration,
    ) -> Result<Vec<Said>, StoreError> {
        let deadline = Instant::now() + wait;

        loop {
            // listened for before the store is read, so nothing said in between is missed
            let rung = self.bell.notified();

            let waiting = self.said.waiting(client, page).await?;
            if !waiting.is_empty() || Instant::now() >= deadline {
                return Ok(waiting);
            }

            tokio::select! {
                _ = rung => {}
                _ = tokio::time::sleep_until(deadline) => {}
            }
        }
    }
}
