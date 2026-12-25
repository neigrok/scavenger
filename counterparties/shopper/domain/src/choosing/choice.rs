use std::collections::BTreeSet;

use crate::choosing::pick::Pick;
use crate::listing::{Listing, ListingNumber};
use crate::task::TaskId;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PickError {
    #[error("say in words what to take and why, or what stands in the way")]
    Blank,
    #[error("#{0} is told twice")]
    Twice(u32),
    #[error("this task has no offer #{0}")]
    Unknown(u32),
    #[error("#{0} was never read whole: read its ad, and say then what to tell")]
    Unread(u32),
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
        offers: &[ListingNumber],
        listings: &[Listing],
        unfinished: Vec<String>,
    ) -> Result<Pick, PickError> {
        if words.trim().is_empty() {
            return Err(PickError::Blank);
        }
        let mut told = BTreeSet::new();
        for number in offers {
            if !told.insert(number) {
                return Err(PickError::Twice(number.value()));
            }
            if listings.iter().all(|listing| listing.number() != *number) {
                return Err(PickError::Unknown(number.value()));
            }
            if !self.read.contains(number) {
                return Err(PickError::Unread(number.value()));
            }
        }

        Ok(Pick::new(
            words,
            offers.to_vec(),
            listings.len(),
            unfinished,
        ))
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::listing::{FindingPlace, ItemId};
    use crate::search::{CounterpartyId, OrderId};

    #[test]
    fn only_offers_read_whole_are_told_each_once_and_however_many() {
        let task = TaskId::new(Uuid::from_u128(2));
        let shop = CounterpartyId::new("big-shop");
        let listings = [1, 2, 3, 4, 5, 6].map(|number| {
            let place = FindingPlace::new(OrderId::new(Uuid::from_u128(1)), u64::from(number));
            let item = ItemId::found(&shop, None, place);

            Listing::new(
                task,
                ListingNumber::new(number),
                item,
                shop.clone(),
                place,
                "Blue sofa",
                None,
            )
        });
        let numbers =
            |numbers: &[u32]| numbers.iter().copied().map(ListingNumber::new).collect::<Vec<_>>();
        let choice = Choice::new(task).having_read(&numbers(&[1, 2, 3, 4, 5]));
        let told = |words: &str, offers: &[u32]| {
            choice.pick(words, &numbers(offers), &listings, Vec::new())
        };

        let pick = told("Take the first.", &[1, 2, 3, 4, 5]).unwrap();
        let none = told("Nothing is good enough yet.", &[]).unwrap();
        let refused = [
            told(" ", &[1]),
            told("Take it.", &[1, 1]),
            told("Take it.", &[6]),
            told("Take it.", &[7]),
        ];

        assert_eq!(pick.offers(), numbers(&[1, 2, 3, 4, 5]));
        assert_eq!((none.offers(), none.seen()), (&[][..], 6));
        assert_eq!(
            refused.map(|refused| refused.unwrap_err()),
            [
                PickError::Blank,
                PickError::Twice(1),
                PickError::Unread(6),
                PickError::Unknown(7),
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
