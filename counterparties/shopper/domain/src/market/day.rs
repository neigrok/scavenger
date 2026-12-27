use std::collections::{BTreeMap, BTreeSet};

use time::macros::time;
use time::{Duration, OffsetDateTime, Time};

use crate::listing::ItemId;
use crate::market::shelf::{Shelf, ShelfAd, Standing};
use crate::people::LOCAL_TIME;
use crate::search::{CounterpartyId, SourceState};
use crate::task_search::TaskSearch;

// how one ad did over the day, on every shelf of its task that has it: the same ad often fits several searches
#[derive(Clone, Copy, Debug)]
struct AdDay {
    first_at: OffsetDateTime,
    last_at: OffsetDateTime,
    // when it came to a shelf that was known whole before
    arrived_at: Option<OffsetDateTime>,
    // when it stood on a shelf as that was first known whole
    found_at: Option<OffsetDateTime>,
    gone: Option<Gone>,
}

impl AdDay {
    fn new(shelf: &Shelf, ad: &ShelfAd) -> Self {
        let is_arrival = shelf.known_since().map(|known| ad.first_at() > known);
        let gone = match ad.standing() {
            Standing::Listed | Standing::Missed { .. } => None,
            Standing::Gone { since, at } => Some(Gone { since, at }),
        };

        Self {
            first_at: ad.first_at(),
            last_at: ad.last_at(),
            arrived_at: (is_arrival == Some(true)).then_some(ad.first_at()),
            found_at: (is_arrival == Some(false)).then_some(ad.first_at()),
            gone,
        }
    }

    fn with(self, other: Self) -> Self {
        let first = |one: Option<OffsetDateTime>, two: Option<OffsetDateTime>| {
            one.into_iter().chain(two).min()
        };

        Self {
            first_at: self.first_at.min(other.first_at),
            last_at: self.last_at.max(other.last_at),
            arrived_at: first(self.arrived_at, other.arrived_at),
            found_at: first(self.found_at, other.found_at),
            gone: self.gone.into_iter().chain(other.gone).min_by_key(|gone| gone.at),
        }
    }

    fn is_seen(&self, since: OffsetDateTime) -> bool {
        self.last_at > since
    }

    fn is_new(&self, since: OffsetDateTime) -> bool {
        let is_arrival = self
            .arrived_at
            .is_some_and(|arrived| self.found_at.is_none_or(|found| arrived < found));

        is_arrival && self.first_at > since
    }

    // one that another search still lists fits that search alone now, and is on offer
    fn is_gone(&self, since: OffsetDateTime) -> bool {
        self.gone.is_some_and(|gone| gone.at > since && self.last_at < gone.since)
    }
}

#[derive(Clone, Copy, Debug)]
struct Gone {
    since: OffsetDateTime,
    at: OffsetDateTime,
}

// what a task's watched searches saw of the market since it was last told: how many ads, how many of them new, and how
// many gone, and whose ads these numbers don't tell of
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarketDay {
    since: OffsetDateTime,
    seen: usize,
    new: usize,
    gone: usize,
    // sources that never say all they list
    uncounted: BTreeSet<String>,
    // sources that said nothing since, though they did before
    silent: BTreeSet<String>,
    // a source and the search it lists more for than it can read
    cut_short: BTreeSet<(String, String)>,
}

impl MarketDay {
    const TOLD_AT: Time = time!(9:00);

    // the first morning after it was last told
    pub fn is_due(told_at: OffsetDateTime, now: OffsetDateTime) -> bool {
        let told_at = told_at.to_offset(LOCAL_TIME);
        let that_morning = told_at.replace_time(Self::TOLD_AT);

        if told_at < that_morning {
            return now >= that_morning;
        }

        now >= that_morning + Duration::DAY
    }

    pub fn new(searches: &[TaskSearch], shelves: &[Shelf], since: OffsetDateTime) -> Self {
        let mut ads = BTreeMap::<ItemId, AdDay>::new();
        for shelf in shelves {
            for ad in shelf.ads() {
                let day = AdDay::new(shelf, ad);

                ads.entry(ad.item()).and_modify(|known| *known = known.with(day)).or_insert(day);
            }
        }

        let mut day = Self {
            since,
            seen: ads.values().filter(|ad| ad.is_seen(since)).count(),
            new: ads.values().filter(|ad| ad.is_new(since)).count(),
            gone: ads.values().filter(|ad| ad.is_gone(since)).count(),
            uncounted: BTreeSet::new(),
            silent: BTreeSet::new(),
            cut_short: BTreeSet::new(),
        };
        let telling = shelves.iter().map(Shelf::counterparty).collect::<BTreeSet<_>>();
        for search in searches.iter().filter(|search| search.placed_at() > since) {
            day.add_untold(search, shelves, &telling);
        }

        day
    }

    // the sources a look went to that its numbers say less of than they seem to
    fn add_untold(
        &mut self,
        search: &TaskSearch,
        shelves: &[Shelf],
        telling: &BTreeSet<&CounterpartyId>,
    ) {
        for source in search.sources() {
            match source.state() {
                SourceState::NotForThis { .. } => continue,
                SourceState::Asked
                | SourceState::Looking
                | SourceState::Done
                | SourceState::Failing { .. } => {}
            }

            let title = source.title().to_owned();
            if !telling.contains(source.counterparty()) {
                self.uncounted.insert(title);
                continue;
            }

            let shelf = shelves.iter().find(|shelf| {
                Some(shelf.watch()) == search.schedule()
                    && shelf.counterparty() == source.counterparty()
            });
            match shelf {
                Some(shelf) if shelf.last_roll_at() > self.since => {
                    if !shelf.is_whole() {
                        self.cut_short.insert((title, search.sought().name().to_owned()));
                    }
                }
                Some(_) | None => {
                    self.silent.insert(title);
                }
            }
        }
    }

    pub fn words(&self) -> String {
        let since = self.since.to_offset(LOCAL_TIME);
        let mut words = format!(
            "since {:02}.{:02} {:02}:{:02}: {} ads seen, {} of them new; {} ads gone.",
            since.day(),
            u8::from(since.month()),
            since.hour(),
            since.minute(),
            self.seen,
            self.new,
            self.gone
        );

        for (source, search) in &self.cut_short {
            words.push_str(&format!(
                " {source} lists more for \"{search}\" than can be read, so what is new or gone there isn't known."
            ));
        }
        if !self.silent.is_empty() {
            let silent = self.silent.iter().map(String::as_str).collect::<Vec<_>>().join(", ");
            words.push_str(&format!(
                " Not every search was heard back on from: {silent}."
            ));
        }
        if !self.uncounted.is_empty() {
            let uncounted =
                self.uncounted.iter().map(String::as_str).collect::<Vec<_>>().join(", ");
            words.push_str(&format!(" Not counted at all: {uncounted}."));
        }

        words
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;
    use crate::market::shelf::Roll;
    use crate::search::{OrderId, Source};
    use crate::task::TaskId;
    use crate::watch::WatchId;

    // a roll every six hours from the first look
    fn shelf(watch: u128, source: &str, rolls: &[(&[u128], bool)]) -> Shelf {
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
            WatchId::new(Uuid::from_u128(watch)),
            TaskId::new(Uuid::from_u128(1)),
            CounterpartyId::new(source),
            &roll(0),
        );

        (1..rolls.len()).fold(shelf, |shelf, look| shelf.with_roll(&roll(look)))
    }

    fn look(watch: u128, name: &str, sources: &[(&str, SourceState)]) -> TaskSearch {
        let sources = sources
            .iter()
            .map(|(source, state)| Source::new(CounterpartyId::new(source), source, state.clone()));

        TaskSearch::scheduled(
            OrderId::new(Uuid::from_u128(watch)),
            TaskId::new(Uuid::from_u128(1)),
            name,
            "{}",
            WatchId::new(Uuid::from_u128(watch)),
            datetime!(2026-01-02 4:00 UTC),
        )
        .asked(&sources.collect::<Vec<_>>())
    }

    #[test]
    fn a_day_counts_each_ad_once_across_searches_and_only_what_came_or_went_since() {
        let sofas = shelf(
            1,
            "big-shop",
            &[
                (&[1, 2, 3, 4], true),
                (&[1, 2, 5], true),
                (&[1, 5, 6], true),
                (&[1, 5, 6], true),
            ],
        );
        // it still lists the third, which only left the first search, and had the sixth all along
        let furniture = shelf(
            2,
            "big-shop",
            &[
                (&[1, 3, 6], true),
                (&[1, 3, 5, 6], true),
                (&[1, 3, 5, 6], true),
                (&[1, 3, 5, 6], true),
            ],
        );
        let shelves = [sofas, furniture];

        let whole_time = MarketDay::new(&[], &shelves, datetime!(2026-01-01 5:00 UTC));
        let last_half = MarketDay::new(&[], &shelves, datetime!(2026-01-01 23:00 UTC));

        assert_eq!(
            [whole_time.words(), last_half.words()],
            [
                "since 01.01 09:00: 6 ads seen, 1 of them new; 2 ads gone.",
                "since 02.01 03:00: 4 ads seen, 0 of them new; 1 ads gone.",
            ]
        );
    }

    #[test]
    fn a_day_says_whose_ads_its_numbers_leave_out() {
        let shelves = [
            shelf(
                1,
                "Big shop",
                &[(&[1], false), (&[1], false), (&[2], false), (&[2], false)],
            ),
            shelf(1, "Small shop", &[(&[3], true)]),
        ];
        let looks = [look(
            1,
            "Grey sofa",
            &[
                ("Big shop", SourceState::Looking),
                ("Small shop", SourceState::Asked),
                ("Flea market", SourceState::Done),
                (
                    "Forum",
                    SourceState::NotForThis {
                        reason: "only reports".to_owned(),
                    },
                ),
            ],
        )];

        let day = MarketDay::new(&looks, &shelves, datetime!(2026-01-01 12:00 UTC));

        assert_eq!(
            day.words(),
            "since 01.01 16:00: 2 ads seen, 0 of them new; 0 ads gone. Big shop lists more for \"Grey sofa\" than can \
             be read, so what is new or gone there isn't known. Not every search was heard back on from: Small shop. \
             Not counted at all: Flea market."
        );
    }

    #[test]
    fn a_day_is_told_once_each_morning_at_nine_in_dubai() {
        let is_due = MarketDay::is_due;
        let at_night = datetime!(2026-01-01 22:00 UTC);
        let at_noon = datetime!(2026-01-01 8:00 UTC);

        assert!(!is_due(at_night, datetime!(2026-01-02 4:59 UTC)));
        assert!(is_due(at_night, datetime!(2026-01-02 5:00 UTC)));
        assert!(!is_due(at_noon, datetime!(2026-01-02 4:59 UTC)));
        assert!(is_due(at_noon, datetime!(2026-01-02 5:00 UTC)));
    }
}
