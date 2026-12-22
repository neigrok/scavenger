use std::collections::HashMap;

use counterparty::placing::port::Broker;
use shopper_domain::listing::ListingNumber;
use shopper_domain::task::TaskId;

use crate::chat::{Chat, ChatError};
use crate::findings::Findings;
use crate::repositories::{StoreError, TaskShowingRepository};
use crate::tasks::TaskTables;

#[derive(Debug, thiserror::Error)]
pub enum ShowError {
    #[error("this task doesn't exist")]
    Unknown(TaskId),
    #[error("task {0} has reported no picks")]
    NoPicks(TaskId),
    #[error("this task has no listing #{0}")]
    UnknownListing(u32),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Broker(#[from] counterparty::placing::port::BrokerError),
    #[error(transparent)]
    Chat(#[from] ChatError),
}

pub struct ShowPicks<'a> {
    tables: TaskTables<'a>,
    showings: &'a dyn TaskShowingRepository,
    broker: &'a dyn Broker,
    chat: &'a dyn Chat,
}

impl<'a> ShowPicks<'a> {
    pub fn new(
        tables: TaskTables<'a>,
        showings: &'a dyn TaskShowingRepository,
        broker: &'a dyn Broker,
        chat: &'a dyn Chat,
    ) -> Self {
        Self {
            tables,
            showings,
            broker,
            chat,
        }
    }

    pub async fn run(&self, id: TaskId) -> Result<usize, ShowError> {
        let Some(task) = self.tables.tasks.find(id).await? else {
            return Err(ShowError::Unknown(id));
        };
        let reports = self.tables.reports.by_task(id).await?;
        let picks = reports
            .iter()
            .rev()
            .find_map(|report| report.body().picks())
            .ok_or(ShowError::NoPicks(id))?;
        let listings = self.tables.listings.by_task(id).await?;
        let findings = Findings::new(self.broker);
        let mut photos = HashMap::new();
        for pick in picks.picks() {
            if let Some(listing) = listings.iter().find(|l| l.number() == pick.listing())
                && let Some(photo) = findings.photo(listing.place()).await?
            {
                photos.insert(pick.listing(), photo);
            }
        }
        let shown = self.chat.show_task_picks(&task, picks, &listings, &photos).await?;
        for showing in &shown {
            self.showings.put(showing).await?;
        }
        Ok(shown.len())
    }
}

pub struct ShowListings<'a> {
    tables: TaskTables<'a>,
    showings: &'a dyn TaskShowingRepository,
    broker: &'a dyn Broker,
    chat: &'a dyn Chat,
}

impl<'a> ShowListings<'a> {
    pub fn new(
        tables: TaskTables<'a>,
        showings: &'a dyn TaskShowingRepository,
        broker: &'a dyn Broker,
        chat: &'a dyn Chat,
    ) -> Self {
        Self {
            tables,
            showings,
            broker,
            chat,
        }
    }

    pub async fn run(&self, id: TaskId, numbers: &[ListingNumber]) -> Result<usize, ShowError> {
        if numbers.is_empty() || numbers.len() > 5 {
            return Err(ShowError::UnknownListing(0));
        }
        let Some(task) = self.tables.tasks.find(id).await? else {
            return Err(ShowError::Unknown(id));
        };
        let all = self.tables.listings.by_task(id).await?;
        let mut picked = Vec::new();
        for number in numbers {
            let listing = all
                .iter()
                .find(|l| l.number() == *number)
                .ok_or_else(|| ShowError::UnknownListing(number.value()))?;
            picked.push(listing);
        }
        let findings = Findings::new(self.broker);
        let mut photos = HashMap::new();
        for listing in &picked {
            if let Some(photo) = findings.photo(listing.place()).await? {
                photos.insert(listing.number(), photo);
            }
        }
        let refs = picked.to_vec();
        let shown = self.chat.show_task_listings(&task, &refs, &photos).await?;
        for showing in &shown {
            self.showings.put(showing).await?;
        }
        Ok(shown.len())
    }
}
