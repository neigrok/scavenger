use shopper_domain::batch::{Batch, Write};
use shopper_domain::buying::criteria::Criteria;
use shopper_domain::buying::omission::Stage;
use shopper_domain::buying::purchase::Purchase;
use shopper_domain::buying::vocabulary::Vocabulary;
use shopper_domain::task::TaskId;

use crate::purchases::critic::Critic;
use crate::purchases::read_criteria::{ReadCriteria, ReadCriteriaError};
use crate::purchases::read_purchase::ReadPurchase;
use crate::repositories::{Batches, StoreError};
use crate::sessions::SessionTables;
use crate::tasks::TaskTables;

#[derive(Debug, thiserror::Error)]
pub enum SetCriteriaError {
    #[error(
        "nothing here answers {0}. Give each a wish on something that can be measured or looked up, or set it aside by its \
         name with the reason, which they are told"
    )]
    Unanswered(String),
    #[error(transparent)]
    Reading(#[from] ReadCriteriaError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// keeps what decides a purchase, in place of what did before, with what a sceptic finds it to leave out of their words, and
// says how far the offers found can be judged by it
pub struct SetCriteria<'a> {
    tables: TaskTables<'a>,
    sessions: SessionTables<'a>,
    critic: &'a dyn Critic,
    batches: &'a dyn Batches,
}

impl<'a> SetCriteria<'a> {
    pub fn new(
        tables: TaskTables<'a>,
        sessions: SessionTables<'a>,
        critic: &'a dyn Critic,
        batches: &'a dyn Batches,
    ) -> Self {
        Self {
            tables,
            sessions,
            critic,
            batches,
        }
    }

    pub async fn run(&self, task: TaskId, criteria: Criteria) -> Result<String, SetCriteriaError> {
        let unanswered = criteria.unanswered().into_iter();
        let unanswered =
            unanswered.map(|concern| format!("{} ({})", concern.name(), concern.asks()));
        let unanswered = unanswered.collect::<Vec<_>>();
        if !unanswered.is_empty() {
            return Err(SetCriteriaError::Unanswered(unanswered.join(", ")));
        }

        loop {
            let write = match self.tables.bought.purchases.find(task).await? {
                Some(purchase) => Write::ChangedPurchase(purchase.decided_by(criteria.clone())),
                None => Write::NewPurchase(Purchase::new(task).decided_by(criteria.clone())),
            };
            let mut batch = Batch::new();
            batch.write(write);

            match self.batches.commit(&batch).await {
                Ok(()) => break,
                Err(error) if error.is_outdated() => continue,
                Err(error) => {
                    return Err(StoreError::new("keep a purchase", &error.to_string()).into());
                }
            }
        }

        let purchase = ReadCriteria::new(self.tables, self.sessions, self.critic, self.batches)
            .run(task, Stage::Written)
            .await?;
        let left_out = ReadCriteria::words(&purchase);

        let reading = ReadPurchase::new(self.tables).run(task).await?;
        let dossiers = reading.dossiers();
        let offers = dossiers.len();
        if offers == 0 {
            return Ok(format!(
                "Criteria kept. No offers are found yet to judge by them. {left_out}"
            ));
        }

        let vocabulary = Vocabulary::new(dossiers);
        let said = criteria.variables().into_iter().map(|variable| {
            let saying = vocabulary.offers_saying(variable);

            format!("{variable} {saying}")
        });

        Ok(format!(
            "Criteria kept. How many of the {offers} offers say each thing they ask about: {}. What few or none say, \
             look up for their kinds and keep with note_kind, or ask about under the name the offers have for \
             it.\n{left_out}",
            said.collect::<Vec<_>>().join(", ")
        ))
    }
}
