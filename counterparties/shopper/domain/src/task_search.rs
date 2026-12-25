use time::{Duration, OffsetDateTime};

use crate::report::Report;
use crate::search::{CounterpartyId, OrderId, SearchState, Source, SourceState};
use crate::task::TaskId;
use crate::watch::WatchId;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sought {
    Listings {
        name: String,
        terms: String,
    },
    Report {
        about: String,
        questions: Vec<String>,
        reports: Vec<Report>,
    },
}

impl Sought {
    pub fn name(&self) -> &str {
        match self {
            Sought::Listings { name, .. } => name,
            Sought::Report { about, .. } => about,
        }
    }

    pub fn is_report(&self) -> bool {
        match self {
            Sought::Report { .. } => true,
            Sought::Listings { .. } => false,
        }
    }

    pub fn reports(&self) -> &[Report] {
        match self {
            Sought::Listings { .. } => &[],
            Sought::Report { reports, .. } => reports,
        }
    }
}

// one order a task placed at the broker, and how each counterparty stands to it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskSearch {
    order: OrderId,
    task: TaskId,
    sought: Sought,
    state: SearchState,
    sources: Vec<Source>,
    placed_at: OffsetDateTime,
    over_at: Option<OffsetDateTime>,
    schedule: Option<WatchId>,
    version: u32,
}

impl TaskSearch {
    // a source that hasn't said by then whether it looks, or has only failed so far, isn't waited for
    const ANSWERS_WITHIN: Duration = Duration::minutes(3);
    // the slowest look at a whole market takes under six minutes
    const LOOKS_WITHIN: Duration = Duration::minutes(10);

    pub fn new(order: OrderId, task: TaskId, sought: Sought, placed_at: OffsetDateTime) -> Self {
        Self {
            order,
            task,
            sought,
            state: SearchState::Due,
            sources: Vec::new(),
            placed_at,
            over_at: None,
            schedule: None,
            version: 1,
        }
    }

    pub fn scheduled(
        order: OrderId,
        task: TaskId,
        name: &str,
        terms: &str,
        schedule: WatchId,
        placed_at: OffsetDateTime,
    ) -> Self {
        Self {
            order,
            task,
            sought: Sought::Listings {
                name: name.trim().to_owned(),
                terms: terms.to_owned(),
            },
            state: SearchState::Open,
            sources: Vec::new(),
            placed_at,
            over_at: None,
            schedule: Some(schedule),
            version: 1,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn restored(
        order: OrderId,
        task: TaskId,
        sought: Sought,
        state: SearchState,
        sources: Vec<Source>,
        placed_at: OffsetDateTime,
        over_at: Option<OffsetDateTime>,
        schedule: Option<WatchId>,
        version: u32,
    ) -> Self {
        Self {
            order,
            task,
            sought,
            state,
            sources,
            placed_at,
            over_at,
            schedule,
            version,
        }
    }

    pub fn order(&self) -> OrderId {
        self.order
    }

    pub fn task(&self) -> TaskId {
        self.task
    }

    pub fn sought(&self) -> &Sought {
        &self.sought
    }

    pub fn state(&self) -> SearchState {
        self.state
    }

    pub fn sources(&self) -> &[Source] {
        &self.sources
    }

    pub fn placed_at(&self) -> OffsetDateTime {
        self.placed_at
    }

    pub fn over_at(&self) -> Option<OffsetDateTime> {
        self.over_at
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn schedule(&self) -> Option<WatchId> {
        self.schedule
    }

    pub fn is_scheduled(&self) -> bool {
        self.schedule.is_some()
    }

    // who the order went to. One already heard from is known better by what it said than by what the broker told then
    pub fn asked(self, offered: &[Source]) -> Self {
        let mut sources = self.sources;
        for asked in offered {
            match sources.iter_mut().find(|source| source.counterparty() == asked.counterparty()) {
                Some(source) => {
                    *source = source.clone().with_title(asked.title());
                }
                None => sources.push(asked.clone()),
            }
        }
        let state = match self.state {
            SearchState::Due => SearchState::Open,
            SearchState::Open | SearchState::Closed | SearchState::Failed => self.state,
        };

        Self {
            sources,
            state,
            version: self.version + 1,
            ..self
        }
    }

    // a source that takes the order says how it will look, and what it can't tell
    pub fn taken_by(self, counterparty: &CounterpartyId, says: Option<String>) -> Self {
        let mut taken = self.heard_from(counterparty, SourceState::Looking);
        for source in &mut taken.sources {
            if source.counterparty() == counterparty {
                *source = source.clone().with_says(says.clone());
            }
        }

        taken
    }

    pub fn heard_from(self, counterparty: &CounterpartyId, state: SourceState) -> Self {
        let mut sources = self.sources;
        match sources.iter_mut().find(|source| source.counterparty() == counterparty) {
            Some(source) => {
                *source = source.clone().with_state(state);
            }
            None => sources.push(Source::new(
                counterparty.clone(),
                counterparty.as_str(),
                state,
            )),
        }

        Self {
            sources,
            version: self.version + 1,
            ..self
        }
    }

    pub fn brought_by(self, counterparty: &CounterpartyId) -> Self {
        let Some(source) = self.sources.iter().find(|source| source.counterparty() == counterparty)
        else {
            return self;
        };
        if !matches!(source.state(), SourceState::Failing { .. }) {
            return self;
        }

        self.heard_from(counterparty, SourceState::Looking)
    }

    pub fn reported(self, report: &Report) -> Self {
        let sought = match self.sought {
            Sought::Report {
                about,
                questions,
                reports,
            } if !reports.contains(report) => {
                let mut reports = reports;
                reports.push(report.clone());
                Sought::Report {
                    about,
                    questions,
                    reports,
                }
            }
            other @ (Sought::Listings { .. } | Sought::Report { .. }) => other,
        };

        Self {
            sought,
            version: self.version + 1,
            ..self
        }
    }

    pub fn closed(self, at: OffsetDateTime) -> Self {
        Self {
            state: SearchState::Closed,
            over_at: Some(at),
            version: self.version + 1,
            ..self
        }
    }

    pub fn failed(self, at: OffsetDateTime) -> Self {
        Self {
            state: SearchState::Failed,
            over_at: Some(at),
            version: self.version + 1,
            ..self
        }
    }

    pub fn is_open(&self) -> bool {
        matches!(self.state, SearchState::Due | SearchState::Open)
    }

    // whether each source has looked, or had its time: what was found is all there is, or says who is missing
    pub fn is_over(&self, now: OffsetDateTime) -> bool {
        let age = now - self.placed_at;
        let is_awaited = |source: &Source| match source.state() {
            SourceState::Looking => age < Self::LOOKS_WITHIN,
            SourceState::Asked | SourceState::Failing { .. } => age < Self::ANSWERS_WITHIN,
            SourceState::Done | SourceState::NotForThis { .. } => false,
        };

        match self.state {
            SearchState::Due => age >= Self::ANSWERS_WITHIN,
            SearchState::Open => !self.sources.iter().any(is_awaited),
            SearchState::Closed | SearchState::Failed => true,
        }
    }

    pub fn is_done(&self) -> bool {
        match self.state {
            SearchState::Due => false,
            SearchState::Open => self.sources.iter().all(Source::is_done),
            SearchState::Closed | SearchState::Failed => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;

    #[test]
    fn a_search_is_over_once_each_source_has_looked_or_had_its_time() {
        let placed_at = datetime!(2026-01-01 10:00 UTC);
        let big_shop = CounterpartyId::new("big-shop");
        let small_shop = CounterpartyId::new("small-shop");
        let sought = Sought::Listings {
            name: "Grey sofa".to_owned(),
            terms: "{}".to_owned(),
        };
        let asked = TaskSearch::new(
            OrderId::new(Uuid::from_u128(1)),
            TaskId::new(Uuid::from_u128(2)),
            sought,
            placed_at,
        )
        .asked(&[
            Source::new(big_shop.clone(), "Big shop", SourceState::Asked),
            Source::new(small_shop.clone(), "Small shop", SourceState::Asked),
        ]);

        let half_done = asked.clone().heard_from(&big_shop, SourceState::Done);
        let looking = half_done.clone().heard_from(&small_shop, SourceState::Looking);
        let failing = half_done.clone().heard_from(
            &small_shop,
            SourceState::Failing {
                reason: "it is away".to_owned(),
            },
        );
        let done = half_done.clone().heard_from(&small_shop, SourceState::Done);
        let over_after = |search: &TaskSearch| {
            [1, 4, 11].map(|minutes| search.is_over(placed_at + Duration::minutes(minutes)))
        };

        assert_eq!(over_after(&half_done), [false, true, true]);
        assert_eq!(over_after(&looking), [false, false, true]);
        assert_eq!(over_after(&failing), [false, true, true]);
        assert_eq!(over_after(&done), [true, true, true]);
    }

    #[test]
    fn what_a_source_said_of_how_it_looks_stays_with_it_however_the_look_goes() {
        let big_shop = CounterpartyId::new("big-shop");
        let sought = Sought::Listings {
            name: "Grey sofa".to_owned(),
            terms: "{}".to_owned(),
        };
        let search = TaskSearch::new(
            OrderId::new(Uuid::from_u128(1)),
            TaskId::new(Uuid::from_u128(2)),
            sought,
            datetime!(2026-01-01 10:00 UTC),
        );

        let done = search
            .asked(&[Source::new(
                big_shop.clone(),
                "Big shop",
                SourceState::Asked,
            )])
            .taken_by(&big_shop, Some("Only the newest 100".to_owned()))
            .heard_from(&big_shop, SourceState::Done);

        let source = &done.sources()[0];
        assert_eq!(source.title(), "Big shop");
        assert_eq!(source.state(), &SourceState::Done);
        assert_eq!(source.says(), Some("Only the newest 100"));
    }
}
