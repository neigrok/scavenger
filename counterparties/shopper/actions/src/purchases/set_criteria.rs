use shopper_domain::batch::{Batch, Write};
use shopper_domain::buying::criteria::Criteria;
use shopper_domain::buying::purchase::Purchase;
use shopper_domain::buying::vocabulary::Vocabulary;
use shopper_domain::task::TaskId;

use crate::purchases::read_purchase::ReadPurchase;
use crate::repositories::{Batches, StoreError};
use crate::tasks::TaskTables;

// keeps what decides a purchase, in place of what did before, and says how far the offers found can be judged by it
pub struct SetCriteria<'a> {
    tables: TaskTables<'a>,
    batches: &'a dyn Batches,
}

impl<'a> SetCriteria<'a> {
    pub fn new(tables: TaskTables<'a>, batches: &'a dyn Batches) -> Self {
        Self { tables, batches }
    }

    pub async fn run(&self, task: TaskId, criteria: Criteria) -> Result<String, StoreError> {
        loop {
            let kept = self.tables.bought.purchases.find(task).await?;
            let write = match kept {
                Some(purchase) => Write::ChangedPurchase(purchase.decided_by(criteria.clone())),
                None => Write::NewPurchase(Purchase::new(task).decided_by(criteria.clone())),
            };
            let mut batch = Batch::new();
            batch.write(write);

            match self.batches.commit(&batch).await {
                Ok(()) => break,
                Err(error) if error.is_outdated() => continue,
                Err(error) => {
                    return Err(StoreError::new("keep a purchase", &error.to_string()));
                }
            }
        }

        let reading = ReadPurchase::new(self.tables).run(task).await?;
        let offers = reading.dossiers().len();
        if offers == 0 {
            return Ok("Criteria kept. No offers are found yet to judge by them.".to_owned());
        }

        let vocabulary = Vocabulary::new(reading.dossiers());
        let said = criteria.variables().into_iter().map(|variable| {
            let saying = vocabulary.offers_saying(variable);

            format!("{variable} {saying}")
        });

        Ok(format!(
            "Criteria kept. How many of the {offers} offers say each thing they ask about: {}. What few or none say, \
             look up for their kinds and keep with note_kind, or ask about under the name the offers have for it.",
            said.collect::<Vec<_>>().join(", ")
        ))
    }
}
