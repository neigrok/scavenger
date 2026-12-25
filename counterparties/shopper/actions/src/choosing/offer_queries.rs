use async_trait::async_trait;
use shopper_domain::choosing::sheet::Sheet;

use crate::repositories::StoreError;

#[derive(Debug, thiserror::Error)]
pub enum QueryError {
    #[error("the query doesn't run: {0}")]
    Refused(String),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// asks a sheet a query in SQL, where it is the table "offers" and all there is: a query can neither change nor reach
// anything else
#[async_trait]
pub trait OfferQueries: Send + Sync {
    async fn ask(&self, offers: &Sheet, query: &str) -> Result<Sheet, QueryError>;
}
