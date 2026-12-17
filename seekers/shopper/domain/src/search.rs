use time::OffsetDateTime;
use uuid::Uuid;

use crate::goal::{InquiryNumber, WantNumber};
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

// a finder, by its client id at the broker
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FinderId(String);

impl FinderId {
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
    NotForThis { reason: String },
}

// a finder, as one want sees it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    finder: FinderId,
    // how the place it looks in is called
    title: String,
    state: SourceState,
}

impl Source {
    pub fn new(finder: FinderId, title: &str, state: SourceState) -> Self {
        Self {
            finder,
            title: title.to_owned(),
            state,
        }
    }

    pub fn is_done(&self) -> bool {
        match self.state {
            SourceState::Done | SourceState::NotForThis { .. } => true,
            SourceState::Asked | SourceState::Looking => false,
        }
    }

    pub fn finder(&self) -> &FinderId {
        &self.finder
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
    // reports on an inquiry, one from each finder that has looked it up by now
    Report {
        inquiry: InquiryNumber,
        reports: Vec<Report>,
    },
}

impl Sought {
    pub fn report(inquiry: InquiryNumber) -> Self {
        Self::Report {
            inquiry,
            reports: Vec::new(),
        }
    }
}

// one want's or one inquiry's revision looked for: an order, and how each finder stands to it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Search {
    order: OrderId,
    sought: Sought,
    revision: u32,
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
            state: SearchState::Due,
            sources: Vec::new(),
            placed_at,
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

    // the order is out, offered to these finders by their titles; the log may have told of some of them before
    pub fn asked(self, finders: &[(FinderId, String)]) -> Self {
        let mut sources = self.sources;

        for (finder, title) in finders {
            match sources.iter_mut().find(|source| &source.finder == finder) {
                Some(source) => source.title = title.clone(),
                None => sources.push(Source::new(finder.clone(), title, SourceState::Asked)),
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

    // a finder that registers while the order is open is offered it too, so one unknown until now is taken in
    pub fn heard_from(self, finder: &FinderId, state: SourceState) -> Self {
        let mut sources = self.sources;

        match sources.iter_mut().find(|source| &source.finder == finder) {
            Some(source) => source.state = state,
            None => sources.push(Source::new(finder.clone(), finder.as_str(), state)),
        }

        Self { sources, ..self }
    }

    // a report on what it was asked for; one that looks for things has no use for any
    pub fn reported(mut self, report: &Report) -> Self {
        match &mut self.sought {
            // the same one is told of again when the log is read again
            Sought::Report { reports, .. } if !reports.contains(report) => {
                reports.push(report.clone());
            }
            Sought::Things(_) | Sought::Report { .. } => {}
        }

        self
    }

    pub fn reports(&self) -> &[Report] {
        match &self.sought {
            Sought::Things(_) => &[],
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

    pub fn order(&self) -> OrderId {
        self.order
    }

    pub fn sought(&self) -> &Sought {
        &self.sought
    }

    pub fn revision(&self) -> u32 {
        self.revision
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
