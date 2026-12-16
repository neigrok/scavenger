use shopper_domain::request::Request;

use crate::repositories::{RequestRepository, StoreError};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Start {
    New(Request),
    // the turn was cut off after it started this one, which stands as it was kept then
    Before(Request),
}

// keeps a new request; the send loop has the broker run it
pub struct StartRequest<'a> {
    requests: &'a dyn RequestRepository,
}

impl<'a> StartRequest<'a> {
    pub fn new(requests: &'a dyn RequestRepository) -> Self {
        Self { requests }
    }

    pub async fn run(&self, request: &Request) -> Result<Start, StoreError> {
        let kept = self.requests.add(request).await?;

        if &kept == request {
            return Ok(Start::New(kept));
        }

        Ok(Start::Before(kept))
    }
}
