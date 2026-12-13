use std::collections::BTreeSet;

use crate::ad::{Ad, AdKind, Item};
use crate::category::Category;
use crate::chat::Chat;
use crate::delivery::Delivery;
use crate::money::Price;

// words said in a row, as an item's title and words must say them: "fox 3", "sofa"
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Phrase {
    words: Vec<String>,
}

impl Phrase {
    pub fn new(text: &str) -> Self {
        Self {
            words: Phrase::split(text),
        }
    }

    pub fn text(&self) -> String {
        self.words.join(" ")
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    // lowercase words of letters and digits, whatever stands between them
    pub fn split(text: &str) -> Vec<String> {
        text.split(|letter: char| !letter.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect()
    }

    pub fn said_in(&self, words: &[String]) -> bool {
        if self.words.is_empty() || self.words.len() > words.len() {
            return false;
        }

        words.windows(self.words.len()).any(|said| {
            said.iter().zip(&self.words).all(|(said, wanted)| {
                // a plural says its singular: "sofas" is a "sofa", "boxes" a "box"
                said == wanted
                    || said.strip_suffix('s') == Some(wanted)
                    || said.strip_suffix("es") == Some(wanted)
                    || wanted.strip_suffix('s') == Some(said)
                    || wanted.strip_suffix("es") == Some(said)
            })
        })
    }
}

// what an order is served with: items for sale in its categories that say any of its phrases, at its price
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    categories: BTreeSet<Category>,
    phrases: Vec<Phrase>,
    max_price: Option<Price>,
}

impl Query {
    pub fn new(
        categories: BTreeSet<Category>,
        phrases: Vec<Phrase>,
        max_price: Option<Price>,
    ) -> Self {
        Self {
            categories,
            phrases,
            max_price,
        }
    }

    pub fn categories(&self) -> &BTreeSet<Category> {
        &self.categories
    }

    pub fn phrases(&self) -> &[Phrase] {
        &self.phrases
    }

    pub fn max_price(&self) -> Option<&Price> {
        self.max_price.as_ref()
    }

    // the items of the ad the order takes; an ad passes when any does
    pub fn matched<'a>(&self, ad: &'a Ad) -> Vec<&'a Item> {
        match ad.kind() {
            AdKind::Sale => ad.items().iter().filter(|item| self.takes(item)).collect(),
            AdKind::Wanted | AdKind::Other => Vec::new(),
        }
    }

    pub fn admits(&self, ad: &Ad) -> bool {
        !self.matched(ad).is_empty()
    }

    // what the order is handed: each ad it admits from a chat the finder watches
    pub fn deliveries(&self, ads: &[Ad], chats: &[Chat]) -> Vec<Delivery> {
        let mut deliveries = Vec::new();

        for ad in ads {
            let items = self.matched(ad);
            let chat = chats.iter().find(|chat| chat.id() == ad.post().chat());

            if let Some(chat) = chat
                && !items.is_empty()
            {
                deliveries.push(Delivery::new(chat, ad, &items));
            }
        }

        deliveries
    }

    fn takes(&self, item: &Item) -> bool {
        if !self.categories.contains(&item.category()) {
            return false;
        }

        let said = Phrase::split(&format!("{} {}", item.title(), item.words().join(" ")));

        if !self.phrases.is_empty() && !self.phrases.iter().any(|phrase| phrase.said_in(&said)) {
            return false;
        }

        // a post that states no price, or prices in another currency, is the seeker's to judge
        match (&self.max_price, item.price()) {
            (Some(max), Some(price)) if price.currency() == max.currency() => {
                price.amount() <= max.amount()
            }
            (Some(_) | None, _) => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;
    use crate::chat::ChatId;
    use crate::money::Currency;
    use crate::post::{Post, PostId, PostNumber};
    use crate::reading::AdReading;

    fn aed(amount: u64) -> Price {
        Price::new(amount, Currency::new("AED").unwrap())
    }

    fn ad(kind: AdKind, items: Vec<Item>) -> Ad {
        let post = Post::new(
            PostId::new(ChatId::new(1), PostNumber::new(20)),
            datetime!(2026-12-13 10:00 UTC),
            None,
            "Продаю диван и стол",
        );

        Ad::new(&post, AdReading::new(post.id(), kind, items, "{}"))
    }

    fn sofa(price: Option<Price>) -> Item {
        Item::new(
            "Grey corner sofa",
            Category::Furniture,
            vec!["sofa".to_owned(), "couch".to_owned(), "ikea".to_owned()],
            price,
        )
    }

    fn stroller() -> Item {
        Item::new(
            "Bugaboo Fox 3 stroller",
            Category::BabyKids,
            vec!["stroller".to_owned(), "pram".to_owned()],
            Some(aed(450)),
        )
    }

    fn sofas_up_to(max: u64) -> Query {
        Query::new(
            BTreeSet::from([Category::Furniture]),
            vec![Phrase::new("sofas"), Phrase::new("sectional")],
            Some(aed(max)),
        )
    }

    #[test]
    fn an_order_takes_the_items_of_its_category_that_say_its_words_at_its_price() {
        let sale = ad(AdKind::Sale, vec![sofa(Some(aed(500))), stroller()]);

        let titles = sofas_up_to(500)
            .matched(&sale)
            .iter()
            .map(|item| item.title().to_owned())
            .collect::<Vec<_>>();

        assert_eq!(titles, ["Grey corner sofa"]);
        assert!(!sofas_up_to(400).admits(&sale));
    }

    #[test]
    fn a_post_without_a_price_is_left_to_the_seeker() {
        assert!(sofas_up_to(100).admits(&ad(AdKind::Sale, vec![sofa(None)])));
    }

    #[test]
    fn only_a_sale_is_delivered() {
        assert!(!sofas_up_to(500).admits(&ad(AdKind::Wanted, vec![sofa(Some(aed(300)))])));
    }

    #[test]
    fn a_phrase_is_its_words_in_a_row() {
        let said = Phrase::split("Bugaboo Fox-3 stroller");

        assert!(Phrase::new("fox 3").said_in(&said));
        assert!(Phrase::new("strollers").said_in(&said));
        assert!(!Phrase::new("3 fox").said_in(&said));
        assert!(!Phrase::new("box").said_in(&said));
    }

    #[test]
    fn an_order_without_words_takes_its_whole_category() {
        let furniture = Query::new(BTreeSet::from([Category::Furniture]), Vec::new(), None);

        assert!(furniture.admits(&ad(AdKind::Sale, vec![sofa(None)])));
        assert!(!furniture.admits(&ad(AdKind::Sale, vec![stroller()])));
    }
}
