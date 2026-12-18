use std::collections::BTreeSet;

use counterparty_domain::market::{self, Market, Offer};
use time::OffsetDateTime;

use crate::ad::{Ad, AdKind, Item};
use crate::category::Category;
use crate::chat::Chat;
use crate::delivery::Delivery;
use crate::money::Price;
use crate::post::Post;

// what an order answered yes is served with: each post its query takes, as the posts are read; or the market of all
// it takes, told once, and what of the order the posts can't be checked for
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    Posts(Query),
    Market {
        query: Query,
        not_checked: Vec<String>,
    },
}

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

    // the same things at whatever price
    pub fn without_max_price(self) -> Self {
        Self {
            max_price: None,
            ..self
        }
    }

    // "sofa" or "corner couch" in furniture
    pub fn describe(&self) -> String {
        let quoted =
            self.phrases.iter().map(|phrase| format!("\"{}\"", phrase.text())).collect::<Vec<_>>();
        let sections = self
            .categories
            .iter()
            .map(|category| category.slug().replace('-', " "))
            .collect::<Vec<_>>();

        match quoted.is_empty() {
            true => format!("anything in {}", joined(&sections, "or")),
            false => format!("{} in {}", joined(&quoted, "or"), joined(&sections, "or")),
        }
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

    // what the order is handed: each ad it admits from a chat the counterparty watches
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

    // what the posts offer that the order takes, as one market: a line for each item with a price, in its seller's
    // words, as far back as posts were read (docs/market-orders.md)
    pub fn market(
        &self,
        ads: &[Ad],
        posts: &[Post],
        chats: &[Chat],
        not_checked: &[String],
        looked_at: OffsetDateTime,
    ) -> Market {
        let mut offers = Vec::new();
        let mut unpriced = 0;

        for ad in ads {
            let post = posts.iter().find(|post| post.id() == ad.post());
            let chat = chats.iter().find(|chat| chat.id() == ad.post().chat());
            let (Some(post), Some(chat)) = (post, chat) else {
                continue;
            };
            if post.deleted_at().is_some() {
                continue;
            }

            let posted = ad.posted_at().date().to_string();
            let url = chat.post_url(ad.post().number());
            for item in self.matched(ad) {
                let Some(price) = item.price() else {
                    unpriced += 1;
                    continue;
                };

                let price = market::Price::whole(price.amount(), price.currency().code());
                let words = [item.title(), &format!("posted {posted}"), post.text()];
                let description = format!("{}\nPosted: {posted}\n\n{}", item.title(), post.text());
                offers.push(Offer::new(price, &words, &description).with_url(&url).opened());
            }
        }

        let usernames =
            chats.iter().map(|chat| format!("@{}", chat.username())).collect::<Vec<_>>();
        let market = Market::new(
            &self.describe(),
            &joined(&usernames, "and"),
            looked_at,
            offers,
            unpriced,
        )
        .with_not_checked(not_checked.to_vec());

        match ads.iter().map(Ad::posted_at).min() {
            Some(since) => market.with_since(since),
            None => market,
        }
    }

    fn takes(&self, item: &Item) -> bool {
        if !self.categories.contains(&item.category()) {
            return false;
        }

        let said = Phrase::split(&format!("{} {}", item.title(), item.words().join(" ")));

        if !self.phrases.is_empty() && !self.phrases.iter().any(|phrase| phrase.said_in(&said)) {
            return false;
        }

        // a post that states no price, or prices in another currency, is the owner's to judge
        match (&self.max_price, item.price()) {
            (Some(max), Some(price)) if price.currency() == max.currency() => {
                price.amount() <= max.amount()
            }
            (Some(_) | None, _) => true,
        }
    }
}

// "a, b or c"
pub fn joined(items: &[String], last: &str) -> String {
    match items {
        [] => String::new(),
        [only] => only.clone(),
        [rest @ .., final_item] => format!("{} {last} {final_item}", rest.join(", ")),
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
    fn a_post_without_a_price_is_left_to_the_owner() {
        assert!(sofas_up_to(100).admits(&ad(AdKind::Sale, vec![sofa(None)])));
    }

    #[test]
    fn only_a_sale_is_delivered() {
        assert!(!sofas_up_to(500).admits(&ad(AdKind::Wanted, vec![sofa(Some(aed(300)))])));
    }

    #[test]
    fn a_market_has_a_line_for_each_priced_item_it_takes_in_its_sellers_words_since_the_oldest_post_read()
     {
        let chats = [Chat::new(ChatId::new(1), "@fleamarket", "Flea market")];
        let posted = |number: i32, day: u8, text: &str| {
            let posted_at = datetime!(2026-12-01 10:00 UTC).replace_day(day).unwrap();

            Post::new(
                PostId::new(ChatId::new(1), PostNumber::new(number)),
                posted_at,
                None,
                text,
            )
        };
        let offered = |post: &Post, kind: AdKind, items: Vec<Item>| {
            Ad::new(post, AdReading::new(post.id(), kind, items, "{}"))
        };

        let torn = posted(20, 3, "Torn arm, pick up today");
        let two = posted(21, 5, "Moving out: a sofa and a sofa bed");
        let unpriced = posted(22, 7, "Sofa, ask in private");
        let gone = posted(23, 9, "Sofa, sold").with_deleted_at(datetime!(2026-12-10 0:00 UTC));
        let wanted = posted(24, 11, "Looking for a sofa");
        let stroller_post = posted(25, 13, "Fox 3, as new");
        let posts = [&torn, &two, &unpriced, &gone, &wanted, &stroller_post].map(Clone::clone);

        let ads = [
            offered(&stroller_post, AdKind::Sale, vec![stroller()]),
            offered(&torn, AdKind::Sale, vec![sofa(Some(aed(300)))]),
            offered(
                &two,
                AdKind::Sale,
                vec![
                    sofa(Some(aed(900))),
                    Item::new(
                        "Sofa bed",
                        Category::Furniture,
                        vec!["sofa".to_owned(), "bed".to_owned()],
                        Some(aed(600)),
                    ),
                ],
            ),
            offered(&unpriced, AdKind::Sale, vec![sofa(None)]),
            offered(&gone, AdKind::Sale, vec![sofa(Some(aed(100)))]),
            offered(&wanted, AdKind::Wanted, vec![sofa(Some(aed(200)))]),
        ];
        let sofas = Query::new(
            BTreeSet::from([Category::Furniture]),
            vec![Phrase::new("sofa")],
            None,
        );

        let market = sofas.market(
            &ads,
            &posts,
            &chats,
            &["the fabric".to_owned()],
            datetime!(2026-12-18 09:30 UTC),
        );

        assert_eq!(market.title(), "Market: \"sofa\" in furniture, 4 listings");
        assert_eq!(
            market.text(),
            "\"sofa\" in furniture, on @fleamarket at 2026-12-18 09:30 UTC.\n\
             4 listings posted since 2026-12-03, 1 of them without a price.\n\
             Not checked: the fabric.\n\
             \n\
             AED 300 · 1 · Grey corner sofa · posted 2026-12-03 · Torn arm, pick up today\n\
             AED 600 · 2 · Sofa bed · posted 2026-12-05 · Moving out: a sofa and a sofa bed\n\
             AED 900 · 3 · Grey corner sofa · posted 2026-12-05 · Moving out: a sofa and a sofa bed\n"
        );
        assert_eq!(
            market.lines()[1].1.url(),
            Some("https://t.me/fleamarket/21")
        );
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
