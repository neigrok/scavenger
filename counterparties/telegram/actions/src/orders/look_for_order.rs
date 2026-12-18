use async_trait::async_trait;
use counterparty::taking::courier::Courier;
use counterparty::taking::look::{Again, Look, LookError};
use counterparty::taking::open_orders::OpenOrder;
use telegram_domain::query::Asked;
use time::Duration;
use tokio::sync::watch;

use crate::markets::tell_market::TellMarket;
use crate::posts::look_through_posts::LookThroughPosts;
use crate::repositories::{AdRepository, ChatRepository, PostRepository};
use crate::telegram::Telegram;

// what the counterparty does for an order it answered yes: hands it each post that fits, within the horizon and as more are
// read, or tells it the market of all that fit within the market's reach
pub struct LookForOrder<'a> {
    telegram: &'a dyn Telegram,
    posts: &'a dyn PostRepository,
    ads: &'a dyn AdRepository,
    chats: &'a dyn ChatRepository,
    horizon: Duration,
    reach: Duration,
    news: &'a watch::Sender<()>,
}

impl<'a> LookForOrder<'a> {
    pub fn new(
        telegram: &'a dyn Telegram,
        posts: &'a dyn PostRepository,
        ads: &'a dyn AdRepository,
        chats: &'a dyn ChatRepository,
        horizon: Duration,
        reach: Duration,
        news: &'a watch::Sender<()>,
    ) -> Self {
        Self {
            telegram,
            posts,
            ads,
            chats,
            horizon,
            reach,
            news,
        }
    }
}

#[async_trait]
impl Look<Asked, ()> for LookForOrder<'_> {
    async fn look(
        &self,
        order: &OpenOrder<Asked>,
        _seen: &mut (),
        courier: &Courier<'_>,
    ) -> Result<Again, LookError> {
        match order.query() {
            Asked::Posts(query) => {
                LookThroughPosts::new(
                    self.telegram,
                    self.posts,
                    self.ads,
                    self.chats,
                    self.horizon,
                    self.news,
                )
                .run(order.id(), query, courier)
                .await
            }
            Asked::Market { query, not_checked } => {
                TellMarket::new(self.posts, self.ads, self.chats, self.reach)
                    .run(order.id(), query, not_checked, courier)
                    .await
            }
        }
    }
}
