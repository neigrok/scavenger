use shopper_domain::batch::{Batch, Write};
use shopper_domain::buying::criteria::Criteria;
use shopper_domain::buying::purchase::Purchase;
use shopper_domain::buying::vocabulary::Vocabulary;
use shopper_domain::task::TaskId;

use crate::purchases::critic::Critic;
use crate::purchases::read_criteria::{ReadCriteria, ReadCriteriaError};
use crate::purchases::read_purchase::ReadPurchase;
use crate::repositories::{Batches, StoreError};
use crate::sessions::SessionTables;
use crate::tasks::TaskTables;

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

    pub async fn run(&self, task: TaskId, criteria: Criteria) -> Result<String, ReadCriteriaError> {
        let reading = ReadPurchase::new(self.tables).run(task).await?;
        let judged = Purchase::new(task).decided_by(criteria.clone(), Vec::new());
        let dossiers = reading.dossiers_of(&judged);
        let omissions =
            ReadCriteria::new(self.sessions, self.critic).run(task, &criteria, &dossiers).await?;

        let kept = loop {
            let kept = self.tables.bought.purchases.find(task).await?;
            let (purchase, write) = match kept {
                Some(purchase) => {
                    let decided = purchase.decided_by(criteria.clone(), omissions.clone());
                    (decided.clone(), Write::ChangedPurchase(decided))
                }
                None => {
                    let decided =
                        Purchase::new(task).decided_by(criteria.clone(), omissions.clone());
                    (decided.clone(), Write::NewPurchase(decided))
                }
            };
            let mut batch = Batch::new();
            batch.write(write);

            match self.batches.commit(&batch).await {
                Ok(()) => break purchase,
                Err(error) if error.is_outdated() => continue,
                Err(error) => {
                    return Err(StoreError::new("keep a purchase", &error.to_string()).into());
                }
            }
        };
        let left_out = ReadCriteria::words(&kept);

        let offers = dossiers.len();
        if offers == 0 {
            return Ok(format!(
                "Criteria kept. No offers are found yet to judge by them. {left_out}"
            ));
        }

        let vocabulary = Vocabulary::new(&dossiers);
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
