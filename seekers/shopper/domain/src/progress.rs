use crate::errand::{Errand, Stage};
use crate::goal::Check;
use crate::picks::Ending;
use crate::search::{SearchState, Source, SourceState};

// how far the looking is, for a want or in one place
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Underway,
    Over,
    // the choosing began before it was over
    CutShort,
}

// a place that has something to say of a want
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceProgress {
    title: String,
    look: Look,
    found: usize,
}

impl SourceProgress {
    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn look(&self) -> Look {
        self.look
    }

    pub fn found(&self) -> usize {
        self.found
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WantProgress {
    name: String,
    // none when nobody could be asked
    look: Option<Look>,
    found: usize,
    sources: Vec<SourceProgress>,
}

impl WantProgress {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn look(&self) -> Option<Look> {
        self.look
    }

    pub fn found(&self) -> usize {
        self.found
    }

    pub fn sources(&self) -> &[SourceProgress] {
        &self.sources
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Searching,
    Choosing,
    // with this many picks, shown in a message of their own
    Picked(usize),
    NothingFound,
    Failed,
    Stopped,
}

// how an errand is going, as its person is told: made from what the errand knows, so it says done of nothing that isn't
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    title: String,
    wants: Vec<WantProgress>,
    checks: Vec<Check>,
    found: usize,
    phase: Phase,
}

impl Progress {
    pub fn new(errand: &Errand) -> Self {
        let phase = match errand.stage() {
            Stage::Searching { .. } => Phase::Searching,
            Stage::Sifting | Stage::Comparing(_) | Stage::Answering(_) => Phase::Choosing,
            Stage::Answered(Ending::Picked(picks)) => Phase::Picked(picks.picks().len()),
            Stage::Answered(Ending::NothingFound) => Phase::NothingFound,
            Stage::Answered(Ending::Failed) => Phase::Failed,
            Stage::Stopped => Phase::Stopped,
        };

        let candidates = errand.candidates();
        let wants = errand.goal().wants().iter().filter_map(|want| {
            let order = errand.id().order(want);
            let search = errand.searches().iter().find(|search| search.order() == order)?;
            let found = candidates.iter().filter(|candidate| candidate.orders().contains(&order));
            let found = found.collect::<Vec<_>>();

            let source = |source: &Source| {
                let look = match (source.state(), search.is_done()) {
                    (SourceState::NotForThis { .. }, _) => return None,
                    (SourceState::Done, _) => Look::Over,
                    (SourceState::Asked | SourceState::Looking, true) => Look::CutShort,
                    (SourceState::Asked | SourceState::Looking, false) => Look::Underway,
                };
                let found =
                    found.iter().filter(|candidate| candidate.find().finder() == source.finder());

                Some(SourceProgress {
                    title: source.title().to_owned(),
                    look,
                    found: found.count(),
                })
            };

            let look = match (search.state(), search.is_done()) {
                (SearchState::Failed, _) => None,
                (SearchState::Due | SearchState::Open | SearchState::Closed, true) => {
                    Some(Look::Over)
                }
                (SearchState::Due | SearchState::Open | SearchState::Closed, false) => {
                    Some(Look::Underway)
                }
            };

            Some(WantProgress {
                name: want.name().to_owned(),
                look,
                found: found.len(),
                sources: search.sources().iter().filter_map(source).collect(),
            })
        });

        Self {
            title: errand.goal().title().to_owned(),
            wants: wants.collect(),
            checks: errand.goal().checks().to_vec(),
            found: errand.choices().len(),
            phase,
        }
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn wants(&self) -> &[WantProgress] {
        &self.wants
    }

    pub fn checks(&self) -> &[Check] {
        &self.checks
    }

    // the things there are to choose from, one found for two wants counted once
    pub fn found(&self) -> usize {
        self.found
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    // there is nothing left to tell of
    pub fn is_over(&self) -> bool {
        match self.phase {
            Phase::Searching | Phase::Choosing => false,
            Phase::Picked(_) | Phase::NothingFound | Phase::Failed | Phase::Stopped => true,
        }
    }
}
