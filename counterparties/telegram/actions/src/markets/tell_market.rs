use counterparty::taking::broker::OrderId;
use counterparty::taking::courier::{self, Courier, Parcel};
use counterparty::taking::look::{Again, LookError};
use telegram_domain::query::Query;
use time::{Duration, OffsetDateTime};
use tracing::info;

use crate::repositories::{AdRepository, ChatRepository, PostRepository};

// a market is one finding on its order, reserved under the counterparty's name alone, so a restart never posts a second
const MARKET: &str = "telegram";

// tells a market order what the chats' posts within reach offer that its query takes, once
pub struct TellMarket<'a> {
    posts: &'a dyn PostRepository,
    ads: &'a dyn AdRepository,
    chats: &'a dyn ChatRepository,
    reach: Duration,
}

impl<'a> TellMarket<'a> {
    pub fn new(
        posts: &'a dyn PostRepository,
        ads: &'a dyn AdRepository,
        chats: &'a dyn ChatRepository,
        reach: Duration,
    ) -> Self {
        Self {
            posts,
            ads,
            chats,
            reach,
        }
    }

    pub async fn run(
        &self,
        order: OrderId,
        query: &Query,
        not_checked: &[String],
        courier: &Courier<'_>,
    ) -> Result<Again, LookError> {
        if courier.holds(MARKET) {
            return Ok(Again::Never);
        }

        let now = OffsetDateTime::now_utc();
        let ads = self.ads.posted_since(now - self.reach).await?;
        let chats = self.chats.all().await?;

        let mut posts = Vec::new();
        for chat in &chats {
            let taken = ads.iter().filter(|ad| ad.post().chat() == chat.id() && query.admits(ad));
            let numbers = taken.map(|ad| ad.post().number()).collect::<Vec<_>>();
            posts.extend(self.posts.find_all(chat.id(), &numbers).await?);
        }

        let market = query.market(&ads, &posts, &chats, not_checked, now);

        match courier.deliver(MARKET, &Parcel::market(&market)).await? {
            courier::Delivered::Sent(slot) => {
                info!(%order, %slot, listings = market.read(), "the market is told")
            }
            courier::Delivered::Held => {}
        }

        Ok(Again::Never)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use counterparty::taking::testing::FakeBroker;
    use telegram_domain::category::Category;
    use telegram_domain::query::Phrase;

    use super::*;
    use crate::testing::{FakeAds, FakeChats, FakePosts, order_id, post, sofa_ad, watched_chat};

    #[tokio::test]
    async fn a_market_tells_what_the_posts_within_reach_offer_once() {
        let broker = FakeBroker::new();
        let posts = FakePosts::new();
        let ads = FakeAds::new();
        let chats = FakeChats::new();
        let courier = Courier::assigned(&broker, order_id(1)).await.unwrap();

        chats.put(&watched_chat()).await.unwrap();

        let cheap = post(1, 20);
        let dear = post(1, 21);
        posts.put_all(&[cheap.clone(), dear.clone()]).await.unwrap();
        ads.put_all(&[sofa_ad(&dear, 900), sofa_ad(&cheap, 500)]).await.unwrap();

        let sofas = Query::new(
            BTreeSet::from([Category::Furniture]),
            vec![Phrase::new("sofa")],
            None,
        );
        let long_reach = Duration::days(36_500);
        let tell = TellMarket::new(&posts, &ads, &chats, long_reach);

        let first = tell.run(order_id(1), &sofas, &[], &courier).await;
        let again = tell.run(order_id(1), &sofas, &[], &courier).await;

        let readies = broker.readies.lock().await;
        let uploads = broker.uploads.lock().await;
        let text = uploads
            .iter()
            .find(|(_, _, file)| file.name() == "market.txt")
            .map(|(_, _, file)| String::from_utf8_lossy(file.bytes()).into_owned());
        let lines =
            text.as_deref().and_then(|text| text.split_once("\n\n")).map(|(_, lines)| lines);

        assert!(matches!(first, Ok(Again::Never)));
        assert!(matches!(again, Ok(Again::Never)));
        assert_eq!(readies.len(), 1);
        assert_eq!(
            readies[0].2.title(),
            "Market: \"sofa\" in furniture, 2 listings"
        );
        assert_eq!(
            lines,
            Some(
                "AED 500 · 1 · Grey corner sofa · posted 2026-12-13 · Продаю угловой диван, 500 AED\n\
                 AED 900 · 2 · Grey corner sofa · posted 2026-12-13 · Продаю угловой диван, 500 AED\n"
            )
        );
    }
}
