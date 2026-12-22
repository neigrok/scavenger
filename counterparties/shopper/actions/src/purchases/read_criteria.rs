use std::collections::BTreeSet;

use shopper_domain::batch::{Batch, Write};
use shopper_domain::buying::omission::Stage;
use shopper_domain::buying::purchase::{Purchase, Undecided};
use shopper_domain::buying::value::Variable;
use shopper_domain::buying::vocabulary::Vocabulary;
use shopper_domain::notice::Notice;
use shopper_domain::session::SessionId;
use shopper_domain::task::TaskId;

use crate::purchases::critic::{Critic, CriticError, Decision};
use crate::purchases::read_purchase::ReadPurchase;
use crate::repositories::{Batches, StoreError};
use crate::sessions::SessionTables;
use crate::tasks::TaskTables;

#[derive(Debug, thiserror::Error)]
pub enum ReadCriteriaError {
    #[error(transparent)]
    Undecided(#[from] Undecided),
    #[error(transparent)]
    Critic(#[from] CriticError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// has what decides a purchase read against all its person has said, by someone who didn't write it, unless it was already
// read at this stage and they told nothing since
pub struct ReadCriteria<'a> {
    tables: TaskTables<'a>,
    sessions: SessionTables<'a>,
    critic: &'a dyn Critic,
    batches: &'a dyn Batches,
}

impl<'a> ReadCriteria<'a> {
    const LEADING_KINDS: usize = 5;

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

    pub async fn run(&self, task: TaskId, stage: Stage) -> Result<Purchase, ReadCriteriaError> {
        let told = self.sessions.notices.told(SessionId::task(task.uuid())).await?;
        let said = told.iter().map(Notice::text).collect::<Vec<_>>().join("\n\n");

        loop {
            let reading = ReadPurchase::new(self.tables).run(task).await?;
            let purchase = reading.purchase().clone();
            let criteria = purchase.criteria().ok_or(Undecided)?;
            if purchase.is_read(stage, told.len()) {
                return Ok(purchase);
            }

            let ranking = reading.ranking()?;
            let mut kinds = BTreeSet::new();
            let leading = ranking
                .places()
                .iter()
                .filter_map(|place| reading.dossier(place.listing()))
                .filter(|dossier| kinds.insert(dossier.value(&Variable::new(Variable::KIND))))
                .take(Self::LEADING_KINDS)
                .collect::<Vec<_>>();
            let decision = Decision {
                said: &said,
                criteria,
                vocabulary: &Vocabulary::new(reading.dossiers()),
                leading: &leading,
            };
            let mut omissions = self.critic.read(&decision).await?;
            omissions.retain(|omission| omission.is_quoted_from(&said));

            let read = purchase.read_by_sceptic(stage, told.len(), omissions);
            let mut batch = Batch::new();
            batch.write(Write::ChangedPurchase(read.clone()));
            match self.batches.commit(&batch).await {
                Ok(()) => return Ok(read),
                Err(error) if error.is_outdated() => continue,
                Err(error) => {
                    return Err(StoreError::new("keep a purchase", &error.to_string()).into());
                }
            }
        }
    }

    // as they are told to whoever writes the criteria
    pub fn words(purchase: &Purchase) -> String {
        let omissions = purchase.open_omissions().into_iter().map(|omission| {
            format!(
                "\n- \"{}\" asks for {}: {}",
                omission.words(),
                omission.variable(),
                omission.why()
            )
        });

        match omissions.collect::<String>() {
            none if none.is_empty() => {
                "Read against their words by a sceptic: nothing is left out.".to_owned()
            }
            omissions => format!(
                "Read against their words by a sceptic, who finds left out:{omissions}\nWeigh each, or set it aside \
                 with the reason, which they are told: no advice goes out while one is open. Once they are settled \
                 nobody asks for more, until the finalists are read."
            ),
        }
    }
}
