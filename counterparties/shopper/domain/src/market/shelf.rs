use std::collections::BTreeSet;

use time::{Duration, OffsetDateTime};

use crate::listing::ItemId;
use crate::search::CounterpartyId;
use crate::task::TaskId;
use crate::watch::WatchId;

// what a source lists for a search at one look; whole when it lists nothing beside these
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Roll {
    items: BTreeSet<ItemId>,
    is_whole: bool,
    looked_at: OffsetDateTime,
}

impl Roll {
    // a shelf keeps times to the millisecond, and knows a roll it was told already by its time
    pub fn new(items: BTreeSet<ItemId>, is_whole: bool, looked_at: OffsetDateTime) -> Self {
        Self {
            items,
            is_whole,
            looked_at: looked_at.truncate_to_millisecond(),
        }
    }

    pub fn items(&self) -> &BTreeSet<ItemId> {
        &self.items
    }

    pub fn is_whole(&self) -> bool {
        self.is_whole
    }

    pub fn looked_at(&self) -> OffsetDateTime {
        self.looked_at
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Listed,
    // one whole roll came without it, which happens to an ad still for sale
    Missed {
        since: OffsetDateTime,
    },
    // so did the next: it was sold, taken down, or no longer fits the search
    Gone {
        since: OffsetDateTime,
        at: OffsetDateTime,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShelfAd {
    item: ItemId,
    first_at: OffsetDateTime,
    last_at: OffsetDateTime,
    standing: Standing,
}

impl ShelfAd {
    pub fn new(item: ItemId, listed_at: OffsetDateTime) -> Self {
        Self {
            item,
            first_at: listed_at,
            last_at: listed_at,
            standing: Standing::Listed,
        }
    }

    pub fn restored(
        item: ItemId,
        first_at: OffsetDateTime,
        last_at: OffsetDateTime,
        standing: Standing,
    ) -> Self {
        Self {
            item,
            first_at,
            last_at,
            standing,
        }
    }

    pub fn item(&self) -> ItemId {
        self.item
    }

    pub fn first_at(&self) -> OffsetDateTime {
        self.first_at
    }

    pub fn last_at(&self) -> OffsetDateTime {
        self.last_at
    }

    pub fn standing(&self) -> Standing {
        self.standing
    }

    // an ad put up again after it was gone is a new one
    fn listed(self, at: OffsetDateTime) -> Self {
        match self.standing {
            Standing::Listed | Standing::Missed { .. } => Self {
                last_at: at,
                standing: Standing::Listed,
                ..self
            },
            Standing::Gone { .. } => Self::new(self.item, at),
        }
    }

    fn missed(self, at: OffsetDateTime) -> Self {
        let standing = match self.standing {
            Standing::Listed => Standing::Missed { since: at },
            Standing::Missed { since } => Standing::Gone { since, at },
            Standing::Gone { .. } => self.standing,
        };

        Self { standing, ..self }
    }
}

// what one source lists for one watched search, as its rolls tell it look by look
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shelf {
    watch: WatchId,
    task: TaskId,
    counterparty: CounterpartyId,
    ads: Vec<ShelfAd>,
    // when all of it was seen first: what comes after that is new, and before that only new to the shopper
    known_since: Option<OffsetDateTime>,
    last_roll_at: OffsetDateTime,
    is_whole: bool,
}

impl Shelf {
    // an ad that is gone is counted within a day or so, and then forgotten
    const REMEMBERS_GONE_FOR: Duration = Duration::days(7);

    pub fn new(watch: WatchId, task: TaskId, counterparty: CounterpartyId, roll: &Roll) -> Self {
        let ads = roll.items().iter().map(|item| ShelfAd::new(*item, roll.looked_at()));

        Self {
            watch,
            task,
            counterparty,
            ads: ads.collect(),
            known_since: roll.is_whole().then_some(roll.looked_at()),
            last_roll_at: roll.looked_at(),
            is_whole: roll.is_whole(),
        }
    }

    pub fn restored(
        watch: WatchId,
        task: TaskId,
        counterparty: CounterpartyId,
        ads: Vec<ShelfAd>,
        known_since: Option<OffsetDateTime>,
        last_roll_at: OffsetDateTime,
        is_whole: bool,
    ) -> Self {
        Self {
            watch,
            task,
            counterparty,
            ads,
            known_since,
            last_roll_at,
            is_whole,
        }
    }

    pub fn watch(&self) -> WatchId {
        self.watch
    }

    pub fn task(&self) -> TaskId {
        self.task
    }

    pub fn counterparty(&self) -> &CounterpartyId {
        &self.counterparty
    }

    pub fn ads(&self) -> &[ShelfAd] {
        &self.ads
    }

    pub fn known_since(&self) -> Option<OffsetDateTime> {
        self.known_since
    }

    pub fn last_roll_at(&self) -> OffsetDateTime {
        self.last_roll_at
    }

    // whether its last roll was
    pub fn is_whole(&self) -> bool {
        self.is_whole
    }

    // the log may tell a roll again, and one told twice would miss an ad twice
    pub fn with_roll(self, roll: &Roll) -> Self {
        let looked_at = roll.looked_at();
        if looked_at <= self.last_roll_at {
            return self;
        }

        let mut unknown = roll.items().clone();
        let mut ads = Vec::new();
        for ad in self.ads {
            if unknown.remove(&ad.item()) {
                ads.push(ad.listed(looked_at));
            } else if roll.is_whole() {
                ads.push(ad.missed(looked_at));
            } else {
                ads.push(ad);
            }
        }
        ads.extend(unknown.into_iter().map(|item| ShelfAd::new(item, looked_at)));

        ads.retain(|ad| match ad.standing() {
            Standing::Listed | Standing::Missed { .. } => true,
            Standing::Gone { at, .. } => looked_at - at < Self::REMEMBERS_GONE_FOR,
        });

        Self {
            ads,
            known_since: self.known_since.or(roll.is_whole().then_some(looked_at)),
            last_roll_at: looked_at,
            is_whole: roll.is_whole(),
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;

    fn standings(rolls: &[(&[u128], bool)]) -> Vec<(u128, &'static str)> {
        let first_look = datetime!(2026-01-01 10:00 UTC);
        let roll = |look: usize| {
            let (items, is_whole) = rolls[look];
            let items = items.iter().map(|item| ItemId::new(Uuid::from_u128(*item))).collect();

            Roll::new(
                items,
                is_whole,
                first_look + Duration::hours(6) * look as i32,
            )
        };

        let shelf = Shelf::new(
            WatchId::new(Uuid::from_u128(1)),
            TaskId::new(Uuid::from_u128(2)),
            CounterpartyId::new("big-shop"),
            &roll(0),
        );
        let shelf = (1..rolls.len()).fold(shelf, |shelf, look| shelf.with_roll(&roll(look)));

        let mut standings = Vec::new();
        for ad in shelf.ads() {
            let standing = match ad.standing() {
                Standing::Listed if ad.first_at() > first_look => "new",
                Standing::Listed => "listed",
                Standing::Missed { .. } => "missed",
                Standing::Gone { .. } => "gone",
            };
            standings.push((ad.item().uuid().as_u128(), standing));
        }

        standings
    }

    #[test]
    fn an_ad_is_gone_once_two_whole_rolls_in_a_row_come_without_it() {
        let missed_once = standings(&[(&[1, 2], true), (&[1], true)]);
        let missed_twice = standings(&[(&[1, 2], true), (&[1], true), (&[1], true)]);
        let back_between =
            standings(&[(&[1, 2], true), (&[1], true), (&[1, 2], true), (&[1], true)]);

        assert_eq!(missed_once, [(1, "listed"), (2, "missed")]);
        assert_eq!(missed_twice, [(1, "listed"), (2, "gone")]);
        assert_eq!(back_between, [(1, "listed"), (2, "missed")]);
    }

    #[test]
    fn a_roll_that_is_not_whole_adds_ads_and_misses_none() {
        let cut_short = standings(&[(&[1, 2], true), (&[1], true), (&[3], false), (&[3], false)]);

        assert_eq!(cut_short, [(1, "listed"), (2, "missed"), (3, "new")]);
    }

    #[test]
    fn an_ad_put_up_again_after_it_was_gone_is_a_new_one_and_one_long_gone_is_forgotten() {
        let gone = [(&[1, 2][..], true), (&[1][..], true), (&[1][..], true)];
        let put_up_again = [&gone[..], &[(&[1, 2][..], true)]].concat();
        let a_week_later = [&gone[..], &[(&[1][..], true); 28]].concat();

        assert_eq!(standings(&put_up_again), [(1, "listed"), (2, "new")]);
        assert_eq!(standings(&a_week_later), [(1, "listed")]);
    }

    #[test]
    fn a_roll_told_again_changes_nothing() {
        let looked_at = datetime!(2026-01-01 10:00 UTC);
        let item = ItemId::new(Uuid::from_u128(1));
        let shelf = Shelf::new(
            WatchId::new(Uuid::from_u128(1)),
            TaskId::new(Uuid::from_u128(2)),
            CounterpartyId::new("big-shop"),
            &Roll::new(BTreeSet::from([item]), true, looked_at),
        );
        let empty = Roll::new(BTreeSet::new(), true, looked_at + Duration::hours(6));

        let missed = shelf.with_roll(&empty);

        assert_eq!(missed.clone().with_roll(&empty), missed);
    }
}
