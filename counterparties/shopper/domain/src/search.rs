use time::OffsetDateTime;
use uuid::Uuid;

use crate::goal::{Inquiry, InquiryNumber, Want, WantNumber};
use crate::market::SegmentId;
use crate::report::Report;

// an order at the broker, which is named by the step that asks for it
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OrderId(Uuid);

impl OrderId {
    pub fn new(id: Uuid) -> Self {
        Self(id)
    }

    pub fn uuid(self) -> Uuid {
        self.0
    }
}

// a counterparty, by its client id at the broker
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CounterpartyId(String);

impl CounterpartyId {
    pub fn new(id: &str) -> Self {
        Self(id.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceState {
    Asked,
    Looking,
    // it has looked through all its place has now
    Done,
    // its place keeps turning it away, or some of it can't be read: it tries again, and may yet get through
    Failing { reason: String },
    NotForThis { reason: String },
}

// a counterparty, as one want sees it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    counterparty: CounterpartyId,
    // how the place it looks in is called
    title: String,
    state: SourceState,
}

impl Source {
    pub fn new(counterparty: CounterpartyId, title: &str, state: SourceState) -> Self {
        Self {
            counterparty,
            title: title.to_owned(),
            state,
        }
    }

    pub fn is_done(&self) -> bool {
        match self.state {
            SourceState::Done | SourceState::NotForThis { .. } => true,
            SourceState::Asked | SourceState::Looking | SourceState::Failing { .. } => false,
        }
    }

    // it is expected to be done soon
    pub fn is_awaited(&self) -> bool {
        match self.state {
            SourceState::Asked | SourceState::Looking => true,
            SourceState::Done | SourceState::Failing { .. } | SourceState::NotForThis { .. } => {
                false
            }
        }
    }

    pub fn counterparty(&self) -> &CounterpartyId {
        &self.counterparty
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn state(&self) -> &SourceState {
        &self.state
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchState {
    // its order is still to be published
    Due,
    Open,
    Closed,
    // the broker couldn't be asked
    Failed,
}

// what a search is to bring
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sought {
    // things on offer that would do for a want
    Things(WantNumber),
    // reports on an inquiry, one from each counterparty that has looked it up by now
    Report {
        inquiry: InquiryNumber,
        reports: Vec<Report>,
    },
    // what the things of a segment are offered for, which is kept apart for every errand that names it
    Market(SegmentId),
    // what would do for what matters to its person, concluded by the counterparty that takes the order
    Research,
}

impl Sought {
    pub fn report(inquiry: InquiryNumber) -> Self {
        Self::Report {
            inquiry,
            reports: Vec::new(),
        }
    }
}

// one want's or one inquiry's revision looked for, or a segment's market: an order, and how each counterparty stands to it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Search {
    order: OrderId,
    sought: Sought,
    revision: u32,
    // the errand's watch it goes on for, open until the watch's day; none for one that is over once the choosing begins
    watch: Option<u32>,
    state: SearchState,
    sources: Vec<Source>,
    placed_at: OffsetDateTime,
}

impl Search {
    pub fn new(order: OrderId, sought: Sought, revision: u32, placed_at: OffsetDateTime) -> Self {
        Self {
            order,
            sought,
            revision,
            watch: None,
            state: SearchState::Due,
            sources: Vec::new(),
            placed_at,
        }
    }

    pub fn for_watch(self, watch: u32) -> Self {
        Self {
            watch: Some(watch),
            ..self
        }
    }

    // a search as it was kept
    pub fn restored(self, state: SearchState, sources: Vec<Source>) -> Self {
        Self {
            state,
            sources,
            ..self
        }
    }

    // the order is out, offered to these counterparties by their titles; the log may have told of some of them before
    pub fn asked(self, counterparties: &[(CounterpartyId, String)]) -> Self {
        let mut sources = self.sources;

        for (counterparty, title) in counterparties {
            match sources.iter_mut().find(|source| &source.counterparty == counterparty) {
                Some(source) => source.title = title.clone(),
                None => sources.push(Source::new(counterparty.clone(), title, SourceState::Asked)),
            }
        }

        let state = match self.state {
            SearchState::Due => SearchState::Open,
            SearchState::Open | SearchState::Closed | SearchState::Failed => self.state,
        };

        Self {
            state,
            sources,
            ..self
        }
    }

    // a counterparty that registers while the order is open is offered it too, so one unknown until now is taken in
    pub fn heard_from(self, counterparty: &CounterpartyId, state: SourceState) -> Self {
        let mut sources = self.sources;

        match sources.iter_mut().find(|source| &source.counterparty == counterparty) {
            Some(source) => source.state = state,
            None => sources.push(Source::new(
                counterparty.clone(),
                counterparty.as_str(),
                state,
            )),
        }

        Self { sources, ..self }
    }

    // a source that brings something gets through again
    pub fn brought_by(self, counterparty: &CounterpartyId) -> Self {
        let source = self.sources.iter().find(|source| &source.counterparty == counterparty);

        let Some(SourceState::Failing { .. }) = source.map(Source::state) else {
            return self;
        };

        self.heard_from(counterparty, SourceState::Looking)
    }

    // a report on what it was asked for; one that looks for things has no use for any
    pub fn reported(mut self, report: &Report) -> Self {
        match &mut self.sought {
            // the same one is told of again when the log is read again
            Sought::Report { reports, .. } if !reports.contains(report) => {
                reports.push(report.clone());
            }
            Sought::Things(_) | Sought::Report { .. } | Sought::Market(_) | Sought::Research => {}
        }

        self
    }

    pub fn reports(&self) -> &[Report] {
        match &self.sought {
            Sought::Things(_) | Sought::Market(_) | Sought::Research => &[],
            Sought::Report { reports, .. } => reports,
        }
    }

    pub fn closed(self) -> Self {
        Self {
            state: SearchState::Closed,
            ..self
        }
    }

    pub fn failed(self) -> Self {
        Self {
            state: SearchState::Failed,
            ..self
        }
    }

    // nothing more is to come of it
    pub fn is_done(&self) -> bool {
        match self.state {
            SearchState::Due => false,
            SearchState::Open => self.sources.iter().all(Source::is_done),
            SearchState::Closed | SearchState::Failed => true,
        }
    }

    // some of its sources are expected to be done soon
    pub fn is_awaited(&self) -> bool {
        match self.state {
            SearchState::Due => true,
            SearchState::Open => self.sources.iter().any(Source::is_awaited),
            SearchState::Closed | SearchState::Failed => false,
        }
    }

    // nobody could look, so that nothing came of it doesn't say there is nothing
    pub fn has_failed(&self) -> bool {
        let is_failing = |source: &Source| matches!(source.state, SourceState::Failing { .. });
        let got_through = self.sources.iter().any(|source| source.state == SourceState::Done);

        match self.state {
            SearchState::Failed => true,
            SearchState::Due | SearchState::Open | SearchState::Closed => {
                !got_through && self.sources.iter().any(is_failing)
            }
        }
    }

    // it looks for this want as it stands
    pub fn looks_for(&self, want: &Want) -> bool {
        match self.sought {
            Sought::Things(number) => number == want.number() && self.revision == want.revision(),
            Sought::Report { .. } | Sought::Market(_) | Sought::Research => false,
        }
    }

    // it asks for a report on this inquiry as it stands
    pub fn reports_on(&self, inquiry: &Inquiry) -> bool {
        match &self.sought {
            Sought::Report {
                inquiry: number, ..
            } => *number == inquiry.number() && self.revision == inquiry.revision(),
            Sought::Things(_) | Sought::Market(_) | Sought::Research => false,
        }
    }

    // nobody took it up: each counterparty it was offered to turned it down or never answered, so nothing came of it
    pub fn is_untaken(&self) -> bool {
        self.sources.iter().all(|source| match source.state() {
            SourceState::Asked | SourceState::NotForThis { .. } => true,
            SourceState::Looking | SourceState::Done | SourceState::Failing { .. } => false,
        })
    }

    pub fn order(&self) -> OrderId {
        self.order
    }

    pub fn sought(&self) -> &Sought {
        &self.sought
    }

    pub fn revision(&self) -> u32 {
        self.revision
    }

    pub fn watch(&self) -> Option<u32> {
        self.watch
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
}
