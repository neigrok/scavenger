use time::OffsetDateTime;

use crate::errand::{Errand, Stage};
use crate::goal::Check;
use crate::picks::Ending;
use crate::search::{Search, SearchState, Source, SourceState};
use crate::watch::Round;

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

// how far one place is with a want
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceLook {
    Underway,
    Over,
    // the choosing began before it was over
    CutShort,
    Failed,
    // it never said whether it would look, and the choosing began without it
    Unanswered,
}

// a place that has something to say of a want
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceProgress {
    title: String,
    look: SourceLook,
    found: usize,
}

impl SourceProgress {
    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn look(&self) -> SourceLook {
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

// how far reading a segment's market is
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarketLook {
    Reading,
    // a counterparty told it, now or lately
    Read,
    // nobody tells it, or nobody could be asked
    Untold,
}

// a segment's market, for the wants that name it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarketProgress {
    names: Vec<String>,
    look: MarketLook,
}

impl MarketProgress {
    pub fn names(&self) -> Vec<&str> {
        self.names.iter().map(String::as_str).collect()
    }

    pub fn look(&self) -> MarketLook {
        self.look
    }
}

// how far finding out what to look for is
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResearchLook {
    Underway,
    Over,
}

// how its watch is going, as its person is told
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchProgress {
    // where it looks, each once
    places: Vec<String>,
    since: OffsetDateTime,
    until: OffsetDateTime,
    ended_at: Option<OffsetDateTime>,
    // how many new things it looked at, and how many of them made the picks
    looked_at: u32,
    told: u32,
    // how many it looks at just now
    looking_at: Option<usize>,
}

impl WatchProgress {
    pub fn places(&self) -> Vec<&str> {
        self.places.iter().map(String::as_str).collect()
    }

    pub fn since(&self) -> OffsetDateTime {
        self.since
    }

    pub fn until(&self) -> OffsetDateTime {
        self.until
    }

    pub fn ended_at(&self) -> Option<OffsetDateTime> {
        self.ended_at
    }

    pub fn looked_at(&self) -> u32 {
        self.looked_at
    }

    pub fn told(&self) -> u32 {
        self.told
    }

    pub fn looking_at(&self) -> Option<usize> {
        self.looking_at
    }

    pub fn is_on(&self) -> bool {
        self.ended_at.is_none()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Researching,
    Searching,
    Choosing,
    // with this many picks, shown in a message of their own
    Picked(usize),
    // what they asked, in a message of its own
    Told,
    NothingFound,
    Unresearched,
    Failed,
    Stopped,
}

// how an errand is going, as its person is told: made from what the errand knows, so it says done of nothing that isn't
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    title: String,
    // none when its person named what to look for
    research: Option<ResearchLook>,
    wants: Vec<WantProgress>,
    inquiries: Vec<InquiryProgress>,
    markets: Vec<MarketProgress>,
    checks: Vec<Check>,
    found: usize,
    phase: Phase,
    watch: Option<WatchProgress>,
}

impl Progress {
    pub fn new(errand: &Errand) -> Self {
        // while a round of its watch looks at the news, its person has the answer they had
        let phase = match (errand.stage(), errand.ending()) {
            (Stage::Researching, _) => Phase::Researching,
            (Stage::Searching { .. }, _) => Phase::Searching,
            (Stage::Stopped, _) => Phase::Stopped,
            (_, Some(Ending::Picked(picks))) => Phase::Picked(picks.picks().len()),
            (_, Some(Ending::Told)) => Phase::Told,
            (_, Some(Ending::NothingFound)) => Phase::NothingFound,
            (_, Some(Ending::Unresearched)) => Phase::Unresearched,
            (_, Some(Ending::Failed)) => Phase::Failed,
            (
                Stage::Sifting(_)
                | Stage::Comparing(..)
                | Stage::Answering(..)
                | Stage::Answered(_),
                None,
            ) => Phase::Choosing,
        };

        let research = errand.research().map(|_| match errand.stage() {
            Stage::Researching => ResearchLook::Underway,
            Stage::Searching { .. }
            | Stage::Sifting(_)
            | Stage::Comparing(..)
            | Stage::Answering(..)
            | Stage::Answered(_)
            | Stage::Stopped => ResearchLook::Over,
        });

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
            let search = errand.search_for(want)?;
            let found =
                candidates.iter().filter(|candidate| errand.wants_met(candidate).contains(&want));
            let found = found.collect::<Vec<_>>();

            let source = |source: &Source| {
                let found = found
                    .iter()
                    .filter(|candidate| candidate.find().counterparty() == source.counterparty())
                    .count();
                // what it brought says it looked, if its answer was never heard
                let is_heard = found > 0 || *source.state() != SourceState::Asked;
                let look = match (source.state(), search.is_done()) {
                    (SourceState::NotForThis { .. }, _) => return None,
                    (SourceState::Done, _) => SourceLook::Over,
                    (SourceState::Failing { .. }, _) => SourceLook::Failed,
                    (SourceState::Asked | SourceState::Looking, true) if is_heard => {
                        SourceLook::CutShort
                    }
                    (SourceState::Asked | SourceState::Looking, true) => SourceLook::Unanswered,
                    (SourceState::Asked | SourceState::Looking, false) => SourceLook::Underway,
                };

                Some(SourceProgress {
                    title: source.title().to_owned(),
                    look,
                    found,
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

        // a market known lately was asked of nobody
        let markets = errand.segments().into_iter().filter_map(|segment| {
            let order = errand.id().market_order(segment.id());
            let search = errand.searches().iter().find(|search| search.order() == order)?;
            let names = errand.segment_names(segment.id());

            let is_told = search.sources().is_empty()
                || search.sources().iter().any(|source| *source.state() == SourceState::Done);
            let look = match (search.state(), search.is_done(), is_told) {
                (SearchState::Failed, ..) => MarketLook::Untold,
                (SearchState::Due | SearchState::Open | SearchState::Closed, false, _) => {
                    MarketLook::Reading
                }
                (SearchState::Due | SearchState::Open | SearchState::Closed, true, true) => {
                    MarketLook::Read
                }
                (SearchState::Due | SearchState::Open | SearchState::Closed, true, false) => {
                    MarketLook::Untold
                }
            };

            Some(MarketProgress {
                names: names.into_iter().map(str::to_owned).collect(),
                look,
            })
        });

        // a stopped errand watches nothing, whatever it watched before
        let watch = errand.watch().filter(|_| *errand.stage() != Stage::Stopped);
        let watch = watch.map(|watch| {
            let searches =
                errand.searches().iter().filter(|search| search.watch() == Some(watch.number()));
            let mut places = Vec::new();
            for source in searches.flat_map(Search::sources) {
                let is_for_this = !matches!(source.state(), SourceState::NotForThis { .. });

                if is_for_this && !places.iter().any(|place| place == source.title()) {
                    places.push(source.title().to_owned());
                }
            }
            let looking_at = match errand.stage() {
                Stage::Sifting(round @ Round::News { .. })
                | Stage::Comparing(round @ Round::News { .. }, _) => Some(round.news().len()),
                Stage::Researching
                | Stage::Searching { .. }
                | Stage::Sifting(Round::First)
                | Stage::Comparing(Round::First, _)
                | Stage::Answering(..)
                | Stage::Answered(_)
                | Stage::Stopped => None,
            };

            WatchProgress {
                places,
                since: watch.since(),
                until: watch.until(),
                ended_at: watch.ended_at(),
                looked_at: watch.looked_at(),
                told: watch.told(),
                looking_at,
            }
        });

        Self {
            title: errand.goal().title().to_owned(),
            research,
            wants: wants.collect(),
            inquiries: inquiries.collect(),
            markets: markets.collect(),
            checks: errand.goal().checks().to_vec(),
            found: errand.choices().len(),
            phase,
            watch,
        }
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn research(&self) -> Option<ResearchLook> {
        self.research
    }

    pub fn wants(&self) -> &[WantProgress] {
        &self.wants
    }

    pub fn inquiries(&self) -> &[InquiryProgress] {
        &self.inquiries
    }

    pub fn markets(&self) -> &[MarketProgress] {
        &self.markets
    }

    pub fn checks(&self) -> &[Check] {
        &self.checks
    }

    // the places nothing could be read of, each once
    pub fn unread(&self) -> Vec<&str> {
        let mut unread = Vec::new();

        for source in self.wants.iter().flat_map(WantProgress::sources) {
            let is_unread = source.look == SourceLook::Failed && source.found == 0;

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

    pub fn watch(&self) -> Option<&WatchProgress> {
        self.watch.as_ref()
    }

    // there is nothing left to tell of
    pub fn is_over(&self) -> bool {
        if self.watch.as_ref().is_some_and(WatchProgress::is_on) {
            return false;
        }

        match self.phase {
            Phase::Researching | Phase::Searching | Phase::Choosing => false,
            Phase::Picked(_)
            | Phase::Told
            | Phase::NothingFound
            | Phase::Unresearched
            | Phase::Failed
            | Phase::Stopped => true,
        }
    }
}
