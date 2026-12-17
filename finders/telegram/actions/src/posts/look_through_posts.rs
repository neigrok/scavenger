use async_trait::async_trait;
use finder::courier::Courier;
use finder::look::{Again, Look, LookError};
use finder::open_orders::OpenOrder;
use telegram_domain::query::Query;
use time::{Duration, OffsetDateTime};
use tokio::sync::watch;
use tracing::{info, warn};

use crate::deliveries::deliver_post::{DeliverPost, DeliverPostError, Delivered};
use crate::repositories::{AdRepository, ChatRepository, PostRepository, StoreError};
use crate::telegram::Telegram;

impl From<StoreError> for LookError {
    fn from(error: StoreError) -> Self {
        LookError::new(&error.to_string())
    }
}

// looks for an order in what was posted within the horizon, and again once more of it is read
pub struct LookThroughPosts<'a> {
    telegram: &'a dyn Telegram,
    posts: &'a dyn PostRepository,
    ads: &'a dyn AdRepository,
    chats: &'a dyn ChatRepository,
    horizon: Duration,
    news: &'a watch::Sender<()>,
}

impl<'a> LookThroughPosts<'a> {
    pub fn new(
        telegram: &'a dyn Telegram,
        posts: &'a dyn PostRepository,
        ads: &'a dyn AdRepository,
        chats: &'a dyn ChatRepository,
        horizon: Duration,
        news: &'a watch::Sender<()>,
    ) -> Self {
        Self {
            telegram,
            posts,
            ads,
            chats,
            horizon,
            news,
        }
    }
}

#[async_trait]
impl Look<Query, ()> for LookThroughPosts<'_> {
    async fn look(
        &self,
        order: &OpenOrder<Query>,
        _seen: &mut (),
        courier: &mut Courier<'_>,
    ) -> Result<Again, LookError> {
        let id = order.id();
        let deliver = DeliverPost::new(self.telegram, self.posts, self.chats);
        let mut posts_missed = 0;

        // listened to before the ads are read, so what is added meanwhile is looked at next
        let news = self.news.subscribe();
        let ads = self.ads.posted_since(OffsetDateTime::now_utc() - self.horizon).await?;
        let chats = self.chats.all().await?;

        for delivery in order.query().deliveries(&ads, &chats) {
            let post = delivery.url();

            match deliver.run(&delivery, courier).await {
                Ok(Delivered::Sent(slot)) => info!(order = %id, %slot, post, "delivered"),
                Ok(Delivered::Held | Delivered::Moot) => {}
                Err(DeliverPostError::Broker(error)) if error.closed_order() => {
                    return Err(error.into());
                }
                Err(error) => {
                    warn!(%error, order = %id, post, "the delivery failed, and waits for the next look");
                    posts_missed += 1;
                }
            }
        }

        if posts_missed > 0 {
            return Err(LookError::new(&format!("posts missed: {posts_missed}")));
        }

        Ok(Again::OnNews(news))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use finder::testing::FakeBroker;
    use telegram_domain::category::Category;
    use telegram_domain::query::Phrase;

    use super::*;
    use crate::testing::{
        FakeAds, FakeChats, FakePosts, FakeTelegram, order, order_id, post, sofa_ad, watched_chat,
    };

    #[tokio::test]
    async fn an_order_gets_each_post_that_fits_once_and_waits_for_more_to_be_read() {
        let broker = FakeBroker::new();
        let telegram = FakeTelegram::new();
        let posts = FakePosts::new();
        let ads = FakeAds::new();
        let chats = FakeChats::new();
        let news = watch::Sender::new(());
        let mut courier = Courier::assigned(&broker, order_id(1)).await.unwrap();

        chats.put(&watched_chat()).await.unwrap();
        posts.put_all(&[post(1, 20), post(1, 21)]).await.unwrap();
        ads.put_all(&[sofa_ad(&post(1, 20), 500)]).await.unwrap();

        let sofas = Query::new(
            BTreeSet::from([Category::Furniture]),
            vec![Phrase::new("sofa")],
            None,
        );
        let open = OpenOrder::new(order(1, None), sofas);
        let long_horizon = Duration::days(36_500);
        let look = LookThroughPosts::new(&telegram, &posts, &ads, &chats, long_horizon, &news);

        let Again::OnNews(listening) = look.look(&open, &mut (), &mut courier).await.unwrap()
        else {
            unreachable!("the posts are looked through again on news alone");
        };
        let had_news_at_first = listening.has_changed().unwrap();

        ads.put_all(&[sofa_ad(&post(1, 21), 400)]).await.unwrap();
        news.send_replace(());
        look.look(&open, &mut (), &mut courier).await.unwrap();

        let readies = broker.readies.lock().await;
        let titles = readies.iter().map(|(_, _, envelope)| envelope.title()).collect::<Vec<_>>();

        assert_eq!(
            titles,
            ["Grey corner sofa, 500 AED", "Grey corner sofa, 400 AED"]
        );
        assert!(!had_news_at_first);
        assert!(listening.has_changed().unwrap());
    }
}
