use std::collections::BTreeSet;

use shopper_domain::batch::{Batch, Write};
use shopper_domain::entry::{Entry, EntryRole};
use shopper_domain::needs::{Judged, Meets};
use shopper_domain::notice::NewNotice;
use shopper_domain::picks::Warning;
use shopper_domain::report::Claim;
use shopper_domain::session::SessionId;
use shopper_domain::task::{TaskId, TaskState};
use shopper_domain::task_picks::{ListingPassedOver, ListingPick, ListingPicks, PicksProposal};
use shopper_domain::task_report::{ReportBody, TaskReport};
use time::OffsetDateTime;

use crate::repositories::{Batches, CommitError, StoreError};
use crate::sessions::SessionTables;
use crate::tasks::TaskTables;
use crate::tasks::read_task::TaskReading;

#[derive(Debug, thiserror::Error)]
pub enum ReportPicksError {
    #[error("this task doesn't exist")]
    Unknown(TaskId),
    #[error("task {id} is {state}, so it can't report")]
    Ended { id: TaskId, state: &'static str },
    #[error("this task has no listing #{number}")]
    UnknownListing { number: u32 },
    #[error("the need \"{0}\" wasn't named in this report")]
    UnknownNeed(String),
    #[error("the address {0:?} was not read by this task")]
    UnreadAddress(String),
    #[error("a warning needs an address its claim rests on")]
    WarningWithoutAddress,
    #[error(transparent)]
    Store(#[from] StoreError),
}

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
        loop {
            let Some(task) = self.tables.tasks.find(id).await? else {
                return Err(ReportPicksError::Unknown(id));
            };
            match task.state() {
                TaskState::Stopped => {
                    return Err(ReportPicksError::Ended {
                        id,
                        state: "stopped",
                    });
                }
                TaskState::Failed => {
                    return Err(ReportPicksError::Ended {
                        id,
                        state: "failed",
                    });
                }
                TaskState::Working
                | TaskState::Waiting
                | TaskState::Reported
                | TaskState::Watching => {}
            }
            let listings = self.tables.listings.by_task(id).await?;
            let searches = self.tables.searches.by_task(id).await?;
            let session_id = SessionId::task(id.uuid());
            let Some(session) = self.sessions.sessions.find(session_id).await? else {
                return Err(ReportPicksError::Unknown(id));
            };
            let entries = self.sessions.entries.chapter(session_id, session.chapter()).await?;
            let allowed = allowed_addresses(&entries, &listings, &searches);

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

            let number = self.tables.reports.next_number(id).await?;
            let report = TaskReport::new(id, number, ReportBody::Picks(picks));
            let mut reports = self.tables.reports.by_task(id).await?;
            reports.push(report.clone());
            let watches = self.tables.schedules.by_task(id).await?;
            let watching = task.watch_cadence().is_some()
                && watches.iter().any(|watch| watch.state().is_active());
            let reported = match task.state() {
                TaskState::Watching => task.clone().with_state(TaskState::Watching),
                TaskState::Working | TaskState::Waiting | TaskState::Reported if watching => {
                    let from = listings.iter().map(|l| l.number().value()).max().unwrap_or(0);
                    task.clone().watching(from)
                }
                TaskState::Working | TaskState::Waiting | TaskState::Reported => {
                    if task.watch_cadence().is_some() {
                        task.clone().reported_without_watch()
                    } else {
                        task.clone().with_state(TaskState::Reported)
                    }
                }
                TaskState::Stopped | TaskState::Failed => {
                    return Err(ReportPicksError::Ended {
                        id,
                        state: task.state().name(),
                    });
                }
            };
            let reading = TaskReading {
                task: reported.clone(),
                searches: searches.clone(),
                reports,
                listings,
                watches: watches.clone(),
            };
            let notice =
                NewNotice::task_report(SessionId::chat(task.person()), id, &reading.words(), now);
            let mut batch = Batch::new();
            batch.write(Write::TaskReport(report.clone()));
            batch.write(Write::ChangedTask(reported));
            batch.write(Write::Notice(notice));
            match self.batches.commit(&batch).await {
                Ok(()) => return Ok(report),
                Err(CommitError::OutdatedTask(_)) => continue,
                Err(error) => {
                    return Err(StoreError::new("report picks", &error.to_string()).into());
                }
            }
        }
    }
}

fn allowed_addresses(
    entries: &[Entry],
    listings: &[shopper_domain::listing::Listing],
    searches: &[shopper_domain::task_search::TaskSearch],
) -> BTreeSet<String> {
    let mut urls = BTreeSet::new();
    for entry in entries {
        if (entry.role() == EntryRole::Model || entry.role() == EntryRole::User)
            && let Ok(value) = serde_json::from_str::<serde_json::Value>(entry.blocks())
        {
            collect_urls(&value, &mut urls);
        }
    }
    for listing in listings {
        if let Some(url) = listing.url() {
            urls.insert(url.to_owned());
        }
    }
    for search in searches {
        if let shopper_domain::task_search::Sought::Report { reports, .. } = search.sought() {
            for report in reports {
                for claim in report.claims() {
                    urls.insert(claim.url().to_owned());
                }
            }
        }
    }
    urls
}

fn collect_urls(value: &serde_json::Value, urls: &mut BTreeSet<String>) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, item) in map {
                if key == "url"
                    && let Some(url) = item.as_str()
                {
                    urls.insert(url.to_owned());
                }
                collect_urls(item, urls);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                collect_urls(item, urls);
            }
        }
        serde_json::Value::Null
        | serde_json::Value::Bool(_)
        | serde_json::Value::Number(_)
        | serde_json::Value::String(_) => {}
    }
}
