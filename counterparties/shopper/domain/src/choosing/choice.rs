use std::collections::BTreeSet;

use crate::choosing::pick::{Pick, Picked, Role};
use crate::listing::{Listing, ListingNumber};
use crate::task::TaskId;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PickError {
    #[error("say in words what to take and why, or what stands in the way")]
    Blank,
    #[error("one offer and at most three beside it are told, not {0}")]
    TooMany(usize),
    #[error("the first offer is told as take or nearest, and those beside it as next or ask_first")]
    OutOfPlace,
    #[error("#{0} is told twice")]
    Twice(u32),
    #[error("this task has no offer #{0}")]
    Unknown(u32),
    #[error("#{0} was never read whole: read its ad, and say then what to tell")]
    Unread(u32),
    #[error(
        "#{0} gives no price, so it can't be the one to take: tell it as ask_first beside another, or as nearest"
    )]
    Unpriced(u32),
}

// what is worth waking its agent for while it watches: a query of its offers, and those it found already
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wake {
    query: String,
    known: BTreeSet<ListingNumber>,
}

impl Wake {
    pub fn new(query: &str, known: BTreeSet<ListingNumber>) -> Self {
        Self {
            query: query.trim().to_owned(),
            known,
        }
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn known(&self) -> &BTreeSet<ListingNumber> {
        &self.known
    }
}

// a purchase whose agent chooses by its own judgement. It may tell only of offers whose ads it has read whole
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    task: TaskId,
    read: BTreeSet<ListingNumber>,
    wake: Option<Wake>,
    version: u32,
}

impl Choice {
    const MOST_OFFERS: usize = 4;

    pub fn new(task: TaskId) -> Self {
        Self {
            task,
            read: BTreeSet::new(),
            wake: None,
            version: 1,
        }
    }

    pub fn restored(
        task: TaskId,
        read: BTreeSet<ListingNumber>,
        wake: Option<Wake>,
        version: u32,
    ) -> Self {
        Self {
            task,
            read,
            wake,
            version,
        }
    }

    pub fn task(&self) -> TaskId {
        self.task
    }

    pub fn read(&self) -> &BTreeSet<ListingNumber> {
        &self.read
    }

    pub fn wake(&self) -> Option<&Wake> {
        self.wake.as_ref()
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn having_read(self, ads: &[ListingNumber]) -> Self {
        Self {
            read: &self.read | &ads.iter().copied().collect(),
            version: self.version + 1,
            ..self
        }
    }

    // what its query finds now is known: only what it finds later wakes its agent
    pub fn waking_on(self, query: &str, found: BTreeSet<ListingNumber>) -> Self {
        Self {
            wake: Some(Wake::new(query, found)),
            version: self.version + 1,
            ..self
        }
    }

    // the offers its query finds that it hadn't before, whether they are new or changed since, and itself knowing them
    pub fn woken_by(self, found: &BTreeSet<ListingNumber>) -> (Self, Vec<ListingNumber>) {
        let Some(wake) = &self.wake else {
            return (self, Vec::new());
        };
        let news = found.difference(&wake.known).copied().collect::<Vec<_>>();
        if news.is_empty() {
            return (self, news);
        }

        let known = &wake.known | found;
        let query = wake.query.clone();
        (self.waking_on(&query, known), news)
    }

    pub fn pick(
        &self,
        words: &str,
        offers: Vec<Picked>,
        listings: &[Listing],
        unfinished: Vec<String>,
    ) -> Result<Pick, PickError> {
        if words.trim().is_empty() {
            return Err(PickError::Blank);
        }
        if offers.len() > Self::MOST_OFFERS {
            return Err(PickError::TooMany(offers.len()));
        }
        if offers.iter().enumerate().any(|(index, offer)| offer.role().is_first() != (index == 0)) {
            return Err(PickError::OutOfPlace);
        }
        let mut told = BTreeSet::new();
        if let Some(again) = offers.iter().find(|offer| !told.insert(offer.listing())) {
            return Err(PickError::Twice(again.listing().value()));
        }

        let mut priced = Vec::new();
        for offer in offers {
            let number = offer.listing();
            let listing = listings.iter().find(|listing| listing.number() == number);
            let Some(listing) = listing else {
                return Err(PickError::Unknown(number.value()));
            };
            if !self.read.contains(&number) {
                return Err(PickError::Unread(number.value()));
            }
            let price = listing.offer().price().cloned();
            if offer.role() == Role::Take && price.is_none() {
                return Err(PickError::Unpriced(number.value()));
            }

            priced.push(offer.priced(price));
        }

        Ok(Pick::new(words, priced, listings.len(), unfinished))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use uuid::Uuid;

    use super::*;
    use crate::buying::offer::{Currency, Money, Offer};
    use crate::buying::value::Number;
    use crate::listing::{FindingPlace, ItemId};
    use crate::search::{CounterpartyId, OrderId};

    fn listing(number: u32, price: Option<f64>) -> Listing {
        let shop = CounterpartyId::new("big-shop");
        let place = FindingPlace::new(OrderId::new(Uuid::from_u128(1)), u64::from(number));
        let price = price.map(|price| Money::new(Number::new(price), Currency::new("AED")));

        Listing::new(
            TaskId::new(Uuid::from_u128(2)),
            ListingNumber::new(number),
            ItemId::found(&shop, None, place),
            shop,
            place,
            "Blue sofa",
            None,
        )
        .with_offer(Offer::new(price, BTreeMap::new()))
    }

    #[test]
    fn only_offers_read_whole_are_told_the_one_to_take_first_and_at_its_ads_price() {
        let listings = [
            listing(1, Some(1000.0)),
            listing(2, None),
            listing(3, Some(900.0)),
        ];
        let choice = Choice::new(TaskId::new(Uuid::from_u128(2)));
        let choice = choice.having_read(&[ListingNumber::new(1), ListingNumber::new(2)]);
        let told = |offers: &[(u32, Role)]| {
            let offers = offers.iter().map(|(number, role)| {
                Picked::new(ListingNumber::new(*number), *role, "Blue sofa")
                    .estimated_at(Some(Number::new(1200.0)), None)
            });

            choice.pick("Take the sofa.", offers.collect(), &listings, Vec::new())
        };

        let pick = told(&[(1, Role::Take), (2, Role::AskFirst)]).unwrap();
        let refused = [
            told(&[(1, Role::Next)]),
            told(&[(1, Role::Take), (2, Role::Take)]),
            told(&[(1, Role::Take), (1, Role::Next)]),
            told(&[1, 2, 3, 4, 5].map(|number| (number, Role::Next))),
            told(&[(3, Role::Take)]),
            told(&[(4, Role::Take)]),
            told(&[(2, Role::Take)]),
        ];

        let take = &pick.offers()[0];
        assert_eq!(take.price().unwrap().to_string(), "1,000 AED");
        assert_eq!(take.usual_price().unwrap().to_string(), "1,200 AED");
        assert_eq!(pick.offers()[1].price(), None);
        assert_eq!(pick.seen(), 3);
        assert_eq!(
            refused.map(|refused| refused.unwrap_err()),
            [
                PickError::OutOfPlace,
                PickError::OutOfPlace,
                PickError::Twice(1),
                PickError::TooMany(5),
                PickError::Unread(3),
                PickError::Unknown(4),
                PickError::Unpriced(2),
            ]
        );
    }

    #[test]
    fn its_agent_is_woken_once_by_each_offer_its_query_finds_after_it_was_set() {
        let numbers = |numbers: &[u32]| {
            numbers.iter().copied().map(ListingNumber::new).collect::<BTreeSet<_>>()
        };
        let choice = Choice::new(TaskId::new(Uuid::from_u128(2)));
        let choice = choice.waking_on("SELECT number FROM offers", numbers(&[1, 2]));

        let (choice, at_first) = choice.woken_by(&numbers(&[1, 2]));
        let (choice, by_another) = choice.woken_by(&numbers(&[2, 5]));
        let (_, again) = choice.woken_by(&numbers(&[1, 2, 5]));

        assert_eq!(at_first, []);
        assert_eq!(by_another, [ListingNumber::new(5)]);
        assert_eq!(again, []);
    }
}
