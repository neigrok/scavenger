use std::collections::BTreeSet;

use llm::claude::read_addresses;
use llm::conversation::Message;
use shopper_domain::entry::EntryRole;
use shopper_domain::needs::{Judged, Meets};
use shopper_domain::report::Claim;
use shopper_domain::session::SessionId;
use shopper_domain::task::TaskId;
use shopper_domain::task_picks::{
    ListingPassedOver, ListingPick, ListingPicks, PicksProposal, Warning,
};
use shopper_domain::task_report::{ReportBody, TaskReport};
use time::OffsetDateTime;

use crate::repositories::{Batches, StoreError};
use crate::sessions::SessionTables;
use crate::sessions::journal::restored;
use crate::tasks::TaskTables;
use crate::tasks::report::{ReportError, ReportTask};

#[derive(Debug, thiserror::Error)]
pub enum ReportPicksError {
    #[error("this task has no listing #{number}")]
    UnknownListing { number: u32 },
    #[error("the need \"{0}\" wasn't named in this report")]
    UnknownNeed(String),
    #[error("the address {0:?} was not read by this task")]
    UnreadAddress(String),
    #[error("a warning needs an address its claim rests on")]
    WarningWithoutAddress,
    #[error(transparent)]
    Report(#[from] ReportError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// reports a task's picks: each of a listing it found, judged against its needs, with no address the task never read
pub struct ReportPicks<'a> {
    tables: TaskTables<'a>,
    sessions: SessionTables<'a>,
    batches: &'a dyn Batches,
}

impl<'a> ReportPicks<'a> {
    pub fn new(
        tables: TaskTables<'a>,
        sessions: SessionTables<'a>,
        batches: &'a dyn Batches,
    ) -> Self {
        Self {
            tables,
            sessions,
            batches,
        }
    }

    pub async fn run(
        &self,
        id: TaskId,
        proposal: PicksProposal,
        now: OffsetDateTime,
    ) -> Result<TaskReport, ReportPicksError> {
        let listings = self.tables.listings.by_task(id).await?;
        let allowed = self.read_by(id).await?;

        let mut picks = Vec::new();
        for draft in &proposal.picks {
            if !listings.iter().any(|listing| listing.number() == draft.listing) {
                return Err(ReportPicksError::UnknownListing {
                    number: draft.listing.value(),
                });
            }
            let mut judged = Vec::new();
            for need in &proposal.needs {
                let Some(found) = draft.judged.iter().find(|j| j.need == need.what()) else {
                    judged.push(Judged::new(need, Meets::Unknown, ""));
                    continue;
                };
                let source = match &found.source_url {
                    Some(url) => {
                        let url = url.trim();
                        if url.is_empty() {
                            None
                        } else if !allowed.contains(url) {
                            return Err(ReportPicksError::UnreadAddress(url.to_owned()));
                        } else {
                            Some(Claim::new(&found.why, "", None, url))
                        }
                    }
                    None => None,
                };
                judged.push(Judged::new(need, found.meets, &found.why).with_source(source));
            }
            for found in &draft.judged {
                if !proposal.needs.iter().any(|need| need.what() == found.need) {
                    return Err(ReportPicksError::UnknownNeed(found.need.clone()));
                }
            }
            picks.push(ListingPick::new(
                draft.listing,
                &draft.name,
                draft.price.as_deref(),
                draft.market.as_deref(),
                &draft.speaks_for,
                draft.speaks_against.as_deref(),
                judged,
            ));
        }

        let mut warnings = Vec::new();
        for draft in &proposal.warnings {
            let url = draft.source_url.trim();
            if url.is_empty() {
                return Err(ReportPicksError::WarningWithoutAddress);
            }
            if !allowed.contains(url) {
                return Err(ReportPicksError::UnreadAddress(url.to_owned()));
            }
            warnings.push(Warning::new(
                &draft.text,
                Claim::new(&draft.text, "", None, url),
            ));
        }
        let passed_over = proposal
            .passed_over
            .iter()
            .map(|(why, numbers)| ListingPassedOver::new(why, numbers.clone()))
            .collect();
        let picks = ListingPicks::new(&proposal.advice, warnings, picks, passed_over);

        let reported = ReportTask::new(self.tables, self.batches)
            .run(id, ReportBody::Picks(picks), now)
            .await?;

        Ok(reported)
    }

    // every address the task has read, in any chapter of its transcript: pages it searched and fetched itself, its
    // listings, and what the reports it asked for rest on
    async fn read_by(&self, id: TaskId) -> Result<BTreeSet<String>, StoreError> {
        let listings = self.tables.listings.by_task(id).await?;
        let searches = self.tables.searches.by_task(id).await?;
        let mut entries = self.sessions.entries.by_session(SessionId::task(id.uuid())).await?;
        entries.retain(|entry| entry.role() == EntryRole::Model);
        let messages = restored(&entries)
            .map_err(|error| StoreError::new("read a task's transcript", &error.to_string()))?;

        let mut addresses = BTreeSet::new();
        for message in &messages {
            if let Message::Model(reply) = message {
                addresses.extend(read_addresses(reply));
            }
        }
        for listing in &listings {
            addresses.extend(listing.url().map(str::to_owned));
        }
        for report in searches.iter().flat_map(|search| search.sought().reports()) {
            addresses.extend(report.claims().map(|claim| claim.url().to_owned()));
        }

        Ok(addresses)
    }
}
