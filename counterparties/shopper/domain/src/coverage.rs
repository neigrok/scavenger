use std::collections::BTreeMap;

use crate::search::{CounterpartyId, OrderId, SourceState};
use crate::task_search::{Sought, TaskSearch};

// how far one source looked, over every search it was asked
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceCoverage {
    title: String,
    found: usize,
    // why it hasn't looked to the end; none when it has
    unfinished: Option<String>,
}

impl SourceCoverage {
    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn found(&self) -> usize {
        self.found
    }

    pub fn unfinished(&self) -> Option<&str> {
        self.unfinished.as_deref()
    }

    pub fn words(&self) -> String {
        let found = match self.found {
            0 => "nothing".to_owned(),
            found => found.to_string(),
        };

        match &self.unfinished {
            Some(reason) => format!("{}: {found} so far, not finished ({reason})", self.title),
            None => format!("{}: {found}", self.title),
        }
    }
}

// how much of what is on offer was seen: what each source brought, and who hasn't finished. A source that doesn't sell
// such things isn't missed
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Coverage {
    sources: Vec<SourceCoverage>,
}

impl Coverage {
    pub fn new(searches: &[TaskSearch], found: &[(OrderId, CounterpartyId, usize)]) -> Self {
        let mut sources = BTreeMap::<&CounterpartyId, SourceCoverage>::new();

        for search in searches {
            match search.sought() {
                Sought::Listings { .. } => {}
                Sought::Report { .. } => continue,
            }

            for source in search.sources() {
                let unfinished = match source.state() {
                    SourceState::NotForThis { .. } => continue,
                    SourceState::Done => None,
                    SourceState::Asked => Some("it hasn't answered".to_owned()),
                    SourceState::Looking => Some("still looking".to_owned()),
                    SourceState::Failing { reason } => Some(reason.clone()),
                };
                let brought = found.iter().filter(|(order, counterparty, _)| {
                    *order == search.order() && counterparty == source.counterparty()
                });

                let covered =
                    sources.entry(source.counterparty()).or_insert_with(|| SourceCoverage {
                        title: source.title().to_owned(),
                        found: 0,
                        unfinished: None,
                    });
                covered.found += brought.map(|(_, _, count)| count).sum::<usize>();
                covered.unfinished = covered.unfinished.take().or(unfinished);
            }
        }

        Self {
            sources: sources.into_values().collect(),
        }
    }

    pub fn sources(&self) -> &[SourceCoverage] {
        &self.sources
    }

    // the sources that may have more than was seen
    pub fn unfinished(&self) -> Vec<String> {
        let unfinished = self.sources.iter().filter(|source| source.unfinished.is_some());

        unfinished.map(|source| source.title.clone()).collect()
    }

    pub fn words(&self) -> String {
        match self.sources.as_slice() {
            [] => "nobody was found to ask".to_owned(),
            sources => sources.iter().map(SourceCoverage::words).collect::<Vec<_>>().join("; "),
        }
    }
}
