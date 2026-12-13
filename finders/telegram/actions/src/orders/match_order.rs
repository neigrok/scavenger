use telegram_domain::delivery::Delivery;
use telegram_domain::query::Query;
use time::OffsetDateTime;

use crate::repositories::{AdRepository, ChatRepository, StoreError};

// the posts within the horizon an order's query takes, each a delivery to make
pub struct MatchOrder<'a> {
    ads: &'a dyn AdRepository,
    chats: &'a dyn ChatRepository,
}

impl<'a> MatchOrder<'a> {
    pub fn new(ads: &'a dyn AdRepository, chats: &'a dyn ChatRepository) -> Self {
        Self { ads, chats }
    }

    pub async fn run(
        &self,
        query: &Query,
        since: OffsetDateTime,
    ) -> Result<Vec<Delivery>, StoreError> {
        let ads = self.ads.posted_since(since).await?;
        let chats = self.chats.all().await?;

        Ok(query.deliveries(&ads, &chats))
    }
}
