use std::collections::BTreeSet;

use llm::claude::read_addresses;
use llm::conversation::Message;
use shopper_domain::batch::{Batch, Write};
use shopper_domain::buying::kind::Kind;
use shopper_domain::buying::purchase::Purchase;
use shopper_domain::entry::EntryRole;
use shopper_domain::session::SessionId;
use shopper_domain::task::TaskId;

use crate::repositories::{Batches, StoreError};
use crate::sessions::SessionTables;
use crate::sessions::journal::restored;
use crate::tasks::TaskTables;

#[derive(Debug, thiserror::Error)]
pub enum NoteKindError {
    #[error(
        "{variable} rests on {address:?}, which this task hasn't read: read the page first, and give its address as it is"
    )]
    UnreadAddress { variable: String, address: String },
    #[error(
        "{variable} rises with use, and this doesn't say how used a one it is: say in told_of the {drivers} the page tells \
         it of, or the middle of those it averages over"
    )]
    UnsaidUse { variable: String, drivers: String },
    #[error(transparent)]
    Store(#[from] StoreError),
}

// keeps what was looked up of a kind, for this purchase and every one after it. Each fact rests on a page the task read
pub struct NoteKind<'a> {
    tables: TaskTables<'a>,
    sessions: SessionTables<'a>,
    batches: &'a dyn Batches,
}

impl<'a> NoteKind<'a> {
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

    pub async fn run(&self, task: TaskId, noted: Kind) -> Result<String, NoteKindError> {
        let read = self.read_by(task).await?;
        let unread = noted.facts().iter().find(|fact| !read.contains(fact.source().url()));
        if let Some(fact) = unread {
            return Err(NoteKindError::UnreadAddress {
                variable: fact.variable().to_string(),
                address: fact.source().url().to_owned(),
            });
        }

        let purchase = self.tables.bought.purchases.find(task).await?;
        let criteria = purchase.as_ref().and_then(Purchase::criteria);
        let unsaid =
            criteria.and_then(|criteria| Some((criteria, criteria.of_unsaid_use(&noted)?)));
        if let Some((criteria, variable)) = unsaid {
            let drivers =
                criteria.comparison().drivers().iter().filter(|driver| driver.is_of_use());
            let drivers = drivers.map(|driver| driver.variable().to_string()).collect::<Vec<_>>();

            return Err(NoteKindError::UnsaidUse {
                variable: variable.to_string(),
                drivers: drivers.join(" and "),
            });
        }

        let kept = loop {
            let known = self.tables.bought.kinds.find(noted.name()).await?;
            let (kind, write) = match known {
                Some(known) => {
                    let learned = known.learned(noted.clone());
                    (learned.clone(), Write::ChangedKind(learned))
                }
                None => (noted.clone(), Write::NewKind(noted.clone())),
            };
            let mut batch = Batch::new();
            batch.write(write);

            match self.batches.commit(&batch).await {
                Ok(()) => break kind,
                Err(error) if error.is_outdated() => continue,
                Err(error) => {
                    return Err(StoreError::new("keep a kind", &error.to_string()).into());
                }
            }
        };

        let listings = self.tables.listings.by_task(task).await?;
        let covered =
            listings.iter().filter(|listing| kept.covers_offer(listing.offer().attributes()));
        let covers =
            kept.covers().iter().map(ToString::to_string).collect::<Vec<_>>().join(" and ");

        Ok(format!(
            "Kept: {} ({covers}) with {} facts and {} things nobody says. It covers {} of the {} offers found.",
            kept.name().as_str(),
            kept.facts().len(),
            kept.unfound().len(),
            covered.count(),
            listings.len()
        ))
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
