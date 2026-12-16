use crate::repositories::{PutError, RequestRepository, StoreError};

// has every request sent again to a broker that lost them all with its database
pub struct OweAgain<'a> {
    requests: &'a dyn RequestRepository,
}

impl<'a> OweAgain<'a> {
    pub fn new(requests: &'a dyn RequestRepository) -> Self {
        Self { requests }
    }

    // returns how many requests the broker is owed again
    pub async fn run(&self) -> Result<usize, StoreError> {
        let live = self.requests.all_live().await?;

        for listed in &live {
            // read again when its person changes it in between
            while let Some(request) = self.requests.by_id(listed.id()).await? {
                match self.requests.put(&request.lost_by_broker()).await {
                    Ok(()) => break,
                    Err(PutError::Outdated(_)) => {}
                    Err(PutError::Store(error)) => return Err(error),
                }
            }
        }

        Ok(live.len())
    }
}
