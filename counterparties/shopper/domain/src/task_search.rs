use time::OffsetDateTime;

use crate::market::Segment;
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
    Market {
        segment: Segment,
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
            Sought::Market { segment } => segment.json(),
            Sought::Report { about, .. } => about,
        }
    }

    pub fn reports(&self) -> &[Report] {
        match self {
            Sought::Listings { .. } | Sought::Market { .. } => &[],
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
    watch_until: Option<OffsetDateTime>,
    schedule: Option<WatchId>,
    version: u32,
}

impl TaskSearch {
    pub fn new(order: OrderId, task: TaskId, sought: Sought, placed_at: OffsetDateTime) -> Self {
        Self {
            order,
            task,
            sought,
            state: SearchState::Due,
            sources: Vec::new(),
            placed_at,
            over_at: None,
            watch_until: None,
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
            watch_until: None,
            schedule: Some(schedule),
            version: 1,
        }
    }

    pub fn with_watch_until(self, until: OffsetDateTime) -> Self {
        Self {
            watch_until: Some(until),
            version: self.version + 1,
            ..self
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
        watch_until: Option<OffsetDateTime>,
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
            watch_until,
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

    pub fn watch_until(&self) -> Option<OffsetDateTime> {
        self.watch_until
    }

    pub fn schedule(&self) -> Option<WatchId> {
        self.schedule
    }

    pub fn is_scheduled(&self) -> bool {
        self.schedule.is_some()
    }

    pub fn is_watch(&self) -> bool {
        self.schedule.is_some() || self.watch_until.is_some()
    }

    pub fn asked(self, counterparties: &[(CounterpartyId, String)]) -> Self {
        let mut sources = self.sources;
        for (counterparty, title) in counterparties {
            match sources.iter_mut().find(|source| source.counterparty() == counterparty) {
                Some(source) => {
                    *source = Source::new(counterparty.clone(), title, source.state().clone());
                }
                None => {
                    sources.push(Source::new(counterparty.clone(), title, SourceState::Asked));
                }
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

    pub fn heard_from(self, counterparty: &CounterpartyId, state: SourceState) -> Self {
        let mut sources = self.sources;
        match sources.iter_mut().find(|source| source.counterparty() == counterparty) {
            Some(source) => {
                *source = Source::new(counterparty.clone(), source.title(), state);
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
            other @ (Sought::Listings { .. } | Sought::Market { .. } | Sought::Report { .. }) => {
                other
            }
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

    pub fn is_done(&self) -> bool {
        match self.state {
            SearchState::Due => false,
            SearchState::Open => self.sources.iter().all(Source::is_done),
            SearchState::Closed | SearchState::Failed => true,
        }
    }

    pub fn is_awaited(&self) -> bool {
        match self.state {
            SearchState::Due => true,
            SearchState::Open => self.sources.iter().any(Source::is_awaited),
            SearchState::Closed | SearchState::Failed => false,
        }
    }

    pub fn has_failed(&self) -> bool {
        self.state == SearchState::Failed
    }
}
