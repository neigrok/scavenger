use crate::errand::{Errand, Stage};
use crate::goal::Check;
use crate::picks::Ending;
use crate::search::{Search, SearchState, Source, SourceState};

// how far the looking is, for a want or in one place
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Underway,
    Over,
    // the choosing began before it was over
    CutShort,
    // what is there couldn't be read, or not all of it
    Failed,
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

// how far the reading up on something is
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InquiryProgress {
    about: String,
    // none when nobody could be asked
    look: Option<Look>,
    // how many things were said of it
    said: usize,
}

impl InquiryProgress {
    pub fn about(&self) -> &str {
        &self.about
    }

    pub fn look(&self) -> Option<Look> {
        self.look
    }

    pub fn said(&self) -> usize {
        self.said
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Searching,
    Choosing,
    // with this many picks, shown in a message of their own
    Picked(usize),
    // what they asked, in a message of its own
    Told,
    NothingFound,
    Failed,
    Stopped,
}

// how an errand is going, as its person is told: made from what the errand knows, so it says done of nothing that isn't
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    title: String,
    wants: Vec<WantProgress>,
    inquiries: Vec<InquiryProgress>,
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
            Stage::Answered(Ending::Told) => Phase::Told,
            Stage::Answered(Ending::NothingFound) => Phase::NothingFound,
            Stage::Answered(Ending::Failed) => Phase::Failed,
            Stage::Stopped => Phase::Stopped,
        };

        let look = |search: &Search| match search.state() {
            SearchState::Failed => None,
            SearchState::Due => Some(Look::Underway),
            SearchState::Open | SearchState::Closed if !search.is_done() => Some(Look::Underway),
            SearchState::Open | SearchState::Closed if search.has_failed() => Some(Look::Failed),
            SearchState::Open | SearchState::Closed => {
                match search.sources().iter().all(Source::is_done) {
                    true => Some(Look::Over),
                    false => Some(Look::CutShort),
                }
            }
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
                    (SourceState::Failing { .. }, _) => Look::Failed,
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

            Some(WantProgress {
                name: want.name().to_owned(),
                look: look(search),
                found: found.len(),
                sources: search.sources().iter().filter_map(source).collect(),
            })
        });

        let inquiries = errand.goal().inquiries().iter().filter_map(|inquiry| {
            let order = errand.id().report_order(inquiry);
            let search = errand.searches().iter().find(|search| search.order() == order)?;
            let said = search.reports().iter().map(|report| report.claims().count()).sum();

            Some(InquiryProgress {
                about: inquiry.about().to_owned(),
                look: look(search),
                said,
            })
        });

        Self {
            title: errand.goal().title().to_owned(),
            wants: wants.collect(),
            inquiries: inquiries.collect(),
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

    pub fn inquiries(&self) -> &[InquiryProgress] {
        &self.inquiries
    }

    pub fn checks(&self) -> &[Check] {
        &self.checks
    }

    // the places nothing could be read of, each once
    pub fn unread(&self) -> Vec<&str> {
        let mut unread = Vec::new();

        for source in self.wants.iter().flat_map(WantProgress::sources) {
            let is_unread = source.look == Look::Failed && source.found == 0;

            if is_unread && !unread.contains(&source.title()) {
                unread.push(source.title());
            }
        }

        unread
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
            Phase::Picked(_)
            | Phase::Told
            | Phase::NothingFound
            | Phase::Failed
            | Phase::Stopped => true,
        }
    }
}
