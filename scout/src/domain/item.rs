use std::collections::BTreeSet;

use counterparty::placing::findings::Finding;
use counterparty::placing::ids::OrderId;
use order_content::offer::{OfferPrice, OfferSheet, OfferValue};
use time::OffsetDateTime;

use crate::domain::numbers::{ItemNumber, OrderNumber, TellingNumber};

// one ad as its source knows it. The same thing advertised twice is two items, at one source or at two
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ItemKey {
    source: String,
    name: String,
}

// what an ad said at one time, and where the broker keeps it
#[derive(Clone, Debug, PartialEq)]
pub struct Telling {
    number: TellingNumber,
    order_id: OrderId,
    slot: u64,
    observed_at: OffsetDateTime,
    title: String,
    url: Option<String>,
    listed: OfferSheet,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    number: ItemNumber,
    key: ItemKey,
    latest: Telling,
    earlier: Vec<Telling>,
    // each that found it
    orders: BTreeSet<OrderNumber>,
    // when its source last showed it, whether or not it said anything else
    observed_at: OffsetDateTime,
    seen: Option<TellingNumber>,
    version: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    New,
    Changed(Vec<Change>),
    Seen,
}

// a listed value that isn't what it was when the item was seen; none where it isn't said
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub name: String,
    pub was: Option<String>,
    pub now: Option<String>,
}

impl ItemKey {
    // a source names its ads by their ref; a report or a market has none, and is an item of its own
    pub fn new(finding: &Finding) -> Self {
        let source = finding.holder().as_str().to_owned();
        let name = match finding.envelope().reference() {
            Some(reference) => format!("ref/{reference}"),
            None => format!("finding/{}/{}", finding.order_id().uuid(), finding.n()),
        };

        Self { source, name }
    }

    pub fn stored(source: String, name: String) -> Self {
        Self { source, name }
    }

    // a thing on offer, and not a report or a market
    pub fn is_ad(&self) -> bool {
        self.name.starts_with("ref/")
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn name(&self) -> &str {
        &self.name
    }
}

impl Telling {
    pub fn new(number: TellingNumber, finding: &Finding, listed: OfferSheet) -> Self {
        Self::stored(
            number,
            finding.order_id(),
            finding.n(),
            finding.envelope().observed_at(),
            finding.envelope().title().to_owned(),
            finding.envelope().web_url().map(str::to_owned),
            listed,
        )
    }

    pub fn stored(
        number: TellingNumber,
        order_id: OrderId,
        slot: u64,
        observed_at: OffsetDateTime,
        title: String,
        url: Option<String>,
        listed: OfferSheet,
    ) -> Self {
        Self {
            number,
            order_id,
            slot,
            observed_at,
            title,
            url,
            listed,
        }
    }

    pub fn number(&self) -> TellingNumber {
        self.number
    }

    pub fn order_id(&self) -> OrderId {
        self.order_id
    }

    pub fn slot(&self) -> u64 {
        self.slot
    }

    pub fn observed_at(&self) -> OffsetDateTime {
        self.observed_at
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn url(&self) -> Option<&str> {
        self.url.as_deref()
    }

    pub fn listed(&self) -> &OfferSheet {
        &self.listed
    }

    // a price of nothing is how some pages write that they name none
    pub fn price(&self) -> Option<&OfferPrice> {
        self.listed
            .price()
            .filter(|price| price.amount().parse::<f64>().is_ok_and(|amount| amount > 0.0))
    }

    fn values(&self) -> Vec<(&str, String)> {
        let price =
            self.price().map(|price| ("price", format!("{} {}", price.currency(), price.amount())));
        let attributes = self.listed.attributes().iter().map(|(name, value)| {
            let value = match value {
                OfferValue::Flag(flag) => flag.to_string(),
                OfferValue::Number(number) => number.to_string(),
                OfferValue::Text(text) => text.clone(),
            };

            (name.as_str(), value)
        });

        price.into_iter().chain(attributes).collect()
    }

    pub fn changes_since(&self, earlier: &Telling) -> Vec<Change> {
        let was = earlier.values();
        let now = self.values();
        let said = |values: &[(&str, String)], name: &str| {
            values.iter().find(|(said, _)| *said == name).map(|(_, value)| value.clone())
        };

        let mut changes = Vec::new();
        for (name, value) in &now {
            let before = said(&was, name);

            if before.as_ref() != Some(value) {
                changes.push(Change {
                    name: (*name).to_owned(),
                    was: before,
                    now: Some(value.clone()),
                });
            }
        }
        for (name, value) in &was {
            if said(&now, name).is_none() {
                changes.push(Change {
                    name: (*name).to_owned(),
                    was: Some(value.clone()),
                    now: None,
                });
            }
        }

        changes
    }
}

impl Item {
    pub fn new(number: ItemNumber, key: ItemKey, told: Telling) -> Self {
        Self {
            number,
            key,
            observed_at: told.observed_at,
            latest: told,
            earlier: Vec::new(),
            orders: BTreeSet::new(),
            seen: None,
            version: 0,
        }
    }

    pub fn stored(
        self,
        earlier: Vec<Telling>,
        orders: BTreeSet<OrderNumber>,
        observed_at: OffsetDateTime,
        seen: Option<TellingNumber>,
        version: i64,
    ) -> Self {
        Self {
            earlier,
            orders,
            observed_at,
            seen,
            version,
            ..self
        }
    }

    pub fn number(&self) -> ItemNumber {
        self.number
    }

    pub fn key(&self) -> &ItemKey {
        &self.key
    }

    pub fn latest(&self) -> &Telling {
        &self.latest
    }

    pub fn earlier(&self) -> &[Telling] {
        &self.earlier
    }

    pub fn orders(&self) -> &BTreeSet<OrderNumber> {
        &self.orders
    }

    pub fn observed_at(&self) -> OffsetDateTime {
        self.observed_at
    }

    pub fn seen(&self) -> Option<TellingNumber> {
        self.seen
    }

    pub fn version(&self) -> i64 {
        self.version
    }

    pub fn shown_again(self, observed_at: OffsetDateTime) -> Self {
        Self {
            observed_at: self.observed_at.max(observed_at),
            ..self
        }
    }

    pub fn told_anew(self, told: Telling) -> Self {
        let mut earlier = self.earlier;
        earlier.push(self.latest);

        Self {
            observed_at: self.observed_at.max(told.observed_at),
            latest: told,
            earlier,
            ..self
        }
    }

    // whoever read an answer up to here has seen what it said by then, and nothing it said later
    pub fn seen_through(self, through: TellingNumber) -> Self {
        let tellings = self.earlier.iter().chain([&self.latest]).map(Telling::number);
        let read = tellings.filter(|number| *number <= through).max();

        Self {
            seen: self.seen.max(read),
            ..self
        }
    }

    pub fn news(&self) -> News {
        let Some(seen) = self.seen else {
            return News::New;
        };
        let Some(told_then) = self.earlier.iter().find(|telling| telling.number == seen) else {
            return News::Seen;
        };

        match self.latest.changes_since(told_then) {
            changes if changes.is_empty() => News::Seen,
            changes => News::Changed(changes),
        }
    }
}

#[cfg(test)]
mod tests {
    use order_content::offer::OfferPrice;
    use time::macros::datetime;

    use super::*;

    fn told(number: i64, price: &str, km: Option<f64>) -> Telling {
        Telling::stored(
            TellingNumber::new(number),
            OrderId::new(uuid::Uuid::from_u128(1)),
            1,
            datetime!(2026-01-01 10:00 UTC),
            "Red bicycle".to_owned(),
            None,
            OfferSheet::new(Some(OfferPrice::new(price, "AED"))).with_number("km", km),
        )
    }

    fn bicycle(first: Telling) -> Item {
        let key = ItemKey::stored("big-shop".to_owned(), "ref/bike".to_owned());

        Item::new(ItemNumber::new(1), key, first)
    }

    #[test]
    fn an_item_is_news_until_it_is_confirmed_and_again_once_it_says_something_else() {
        let first = bicycle(told(10, "500", None));
        let seen = first.clone().seen_through(TellingNumber::new(10));
        let cheaper = seen.clone().told_anew(told(20, "400", Some(1000.0)));
        let back = cheaper.clone().told_anew(told(30, "500", None));

        let change = |name: &str, was: Option<&str>, now: Option<&str>| Change {
            name: name.to_owned(),
            was: was.map(str::to_owned),
            now: now.map(str::to_owned),
        };
        assert_eq!(
            [first.news(), seen.news(), cheaper.news(), back.news()],
            [
                News::New,
                News::Seen,
                News::Changed(vec![
                    change("price", Some("AED 500"), Some("AED 400")),
                    change("km", None, Some("1000")),
                ]),
                News::Seen,
            ]
        );
    }

    #[test]
    fn a_cursor_confirms_nothing_that_was_said_after_it() {
        let changed = bicycle(told(10, "500", None)).told_anew(told(20, "400", None));

        let before_both = changed.clone().seen_through(TellingNumber::new(5));
        let between = changed.clone().seen_through(TellingNumber::new(15));
        let after_both = changed.seen_through(TellingNumber::new(25));
        let older_cursor = after_both.clone().seen_through(TellingNumber::new(15));

        assert_eq!(
            [&before_both, &between, &after_both, &older_cursor].map(Item::seen),
            [
                None,
                Some(TellingNumber::new(10)),
                Some(TellingNumber::new(20)),
                Some(TellingNumber::new(20)),
            ]
        );
    }

    #[test]
    fn a_price_of_nothing_is_an_unknown_one() {
        assert_eq!(told(10, "0", None).price(), None);
    }
}
