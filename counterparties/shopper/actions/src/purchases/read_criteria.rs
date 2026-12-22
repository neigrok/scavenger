use std::collections::BTreeSet;

use shopper_domain::buying::criteria::Criteria;
use shopper_domain::buying::dossier::Dossier;
use shopper_domain::buying::omission::Omission;
use shopper_domain::buying::purchase::Purchase;
use shopper_domain::buying::ranking::Ranking;
use shopper_domain::buying::value::Variable;
use shopper_domain::buying::vocabulary::Vocabulary;
use shopper_domain::notice::Notice;
use shopper_domain::session::SessionId;
use shopper_domain::task::TaskId;

use crate::purchases::critic::{Critic, CriticError, Decision};
use crate::repositories::StoreError;
use crate::sessions::SessionTables;

#[derive(Debug, thiserror::Error)]
pub enum ReadCriteriaError {
    #[error(transparent)]
    Critic(#[from] CriticError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// has what decides a purchase read against all its person has said, by someone who didn't write it
pub struct ReadCriteria<'a> {
    sessions: SessionTables<'a>,
    critic: &'a dyn Critic,
}

impl<'a> ReadCriteria<'a> {
    const LEADING_KINDS: usize = 5;

    pub fn new(sessions: SessionTables<'a>, critic: &'a dyn Critic) -> Self {
        Self { sessions, critic }
    }

    pub async fn run(
        &self,
        task: TaskId,
        criteria: &Criteria,
        dossiers: &[Dossier],
    ) -> Result<Vec<Omission>, ReadCriteriaError> {
        let told = self.sessions.notices.told(SessionId::task(task.uuid())).await?;
        let said = told.iter().map(Notice::text).collect::<Vec<_>>().join("\n\n");

        let ranking = Ranking::new(dossiers, criteria);
        let mut kinds = BTreeSet::new();
        let leading = ranking
            .places()
            .iter()
            .filter_map(|place| dossiers.iter().find(|one| one.listing() == place.listing()))
            .filter(|dossier| kinds.insert(dossier.value(&Variable::new(Variable::KIND))))
            .take(Self::LEADING_KINDS)
            .collect::<Vec<_>>();

        let decision = Decision {
            said: &said,
            criteria,
            vocabulary: &Vocabulary::new(dossiers),
            leading: &leading,
        };
        let omissions = self.critic.read(&decision).await?.into_iter();

        Ok(omissions
            .filter(|omission| omission.is_quoted_from(&said) && !criteria.settles(omission))
            .collect())
    }

    // as they are told to whoever writes the criteria
    pub fn words(purchase: &Purchase) -> String {
        let omissions = purchase.omissions().into_iter().map(|omission| {
            format!(
                "\n- \"{}\" asks for {}: {}",
                omission.words(),
                omission.variable(),
                omission.why()
            )
        });

        match omissions.collect::<String>() {
            none if none.is_empty() => {
                "Read against their words by a sceptic, who finds nothing left out.".to_owned()
            }
            omissions => format!(
                "Read against their words by a sceptic, who finds left out:{omissions}\nWeigh each, or set it aside \
                 with the reason, which they are told: no advice goes out while one is open."
            ),
        }
    }
}
