use counterparty_domain::fingerprint::Fingerprint;
use time::OffsetDateTime;

use crate::ad::{Ad, Item};
use crate::chat::Chat;
use crate::money::Price;
use crate::post::{Post, PostId};

// one post handed to an order: delivered once for what it asks, again only when an edit changes a price
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivery {
    post: PostId,
    key: String,
    title: String,
    url: String,
    reference: String,
    observed_at: OffsetDateTime,
    posted_at: OffsetDateTime,
    // of the one thing it brings; none for several, whose prices are each their own
    price: Option<Price>,
}

impl Delivery {
    pub fn new(chat: &Chat, ad: &Ad, items: &[&Item]) -> Self {
        let number = ad.post().number();
        let prices = items
            .iter()
            .map(|item| match item.price() {
                Some(price) => price.to_string(),
                None => "no price".to_owned(),
            })
            .collect::<Vec<_>>();

        let title = match items {
            [] => "A post".to_owned(),
            [only] => format!("{}, {}", only.title(), prices[0]),
            [first, rest @ ..] => {
                format!("{}, {} and {} more", first.title(), prices[0], rest.len())
            }
        };

        Self {
            post: ad.post(),
            key: format!("telegram:{}:{number}:{}", chat.id(), prices.join("|")),
            title,
            url: chat.post_url(number),
            reference: format!("{}/{number}", chat.username()),
            observed_at: ad.revision(),
            posted_at: ad.posted_at(),
            price: match items {
                [only] => only.price().cloned(),
                [] | [_, _, ..] => None,
            },
        }
    }

    // all that is said of it, and each photo by its post and when that was last edited: while this stays the same the
    // photos needn't be fetched again
    pub fn fingerprint(&self, text: &str, photos: &[&Post]) -> Fingerprint {
        let photos = photos
            .iter()
            .map(|photo| {
                format!(
                    "{} {}",
                    photo.id().number(),
                    photo.revision().unix_timestamp()
                )
            })
            .collect::<Vec<_>>()
            .join("\n");

        Fingerprint::new(
            "telegram post 1",
            &[&self.key, &self.title, &self.url, text, &photos],
        )
    }

    pub fn post(&self) -> PostId {
        self.post
    }

    // what makes a delivery the same one again: its reservation is derived from it
    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn reference(&self) -> &str {
        &self.reference
    }

    pub fn observed_at(&self) -> OffsetDateTime {
        self.observed_at
    }

    pub fn posted_at(&self) -> OffsetDateTime {
        self.posted_at
    }

    pub fn price(&self) -> Option<&Price> {
        self.price.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;
    use crate::ad::AdKind;
    use crate::category::Category;
    use crate::chat::ChatId;
    use crate::money::{Currency, Price};
    use crate::post::{Post, PostNumber};
    use crate::reading::AdReading;

    #[test]
    fn a_post_is_delivered_again_only_when_its_price_changes() {
        let chat = Chat::new(ChatId::new(1), "fleamarket", "Flea market");
        let post = Post::new(
            PostId::new(chat.id(), PostNumber::new(20)),
            datetime!(2026-12-13 10:00 UTC),
            None,
            "Big sofa, 500 AED",
        );
        let edited = post.clone().with_edited_at(datetime!(2026-12-13 12:00 UTC));

        let sofa = Item::new("Big sofa", Category::Furniture, Vec::new(), Some(aed(500)));
        let cheaper_sofa = Item::new("Big sofa", Category::Furniture, Vec::new(), Some(aed(400)));

        let first = Delivery::new(&chat, &sale(&post, &sofa), &[&sofa]);
        let retold = Delivery::new(&chat, &sale(&edited, &sofa), &[&sofa]);
        let cheaper = Delivery::new(&chat, &sale(&edited, &cheaper_sofa), &[&cheaper_sofa]);

        assert_eq!(first.key(), retold.key());
        assert_ne!(first.key(), cheaper.key());
        assert_eq!(first.title(), "Big sofa, 500 AED");
        assert_eq!(first.url(), "https://t.me/fleamarket/20");
        assert_eq!(retold.observed_at(), datetime!(2026-12-13 12:00 UTC));
    }

    fn aed(amount: u64) -> Price {
        Price::new(amount, Currency::new("AED").unwrap())
    }

    fn sale(post: &Post, item: &Item) -> Ad {
        Ad::new(
            post,
            AdReading::new(post.id(), AdKind::Sale, vec![item.clone()], "{}"),
        )
    }
}
