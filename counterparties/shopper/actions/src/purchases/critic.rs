use async_trait::async_trait;
use shopper_domain::buying::criteria::Criteria;
use shopper_domain::buying::dossier::Dossier;
use shopper_domain::buying::omission::Omission;
use shopper_domain::buying::vocabulary::Vocabulary;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the criteria can't be read against their words: {reason}")]
pub struct CriticError {
    reason: String,
}

impl CriticError {
    pub fn new(reason: &str) -> Self {
        Self {
            reason: reason.to_owned(),
        }
    }
}

// how a purchase is about to be decided, beside all its person said
#[derive(Clone, Copy, Debug)]
pub struct Decision<'a> {
    pub said: &'a str,
    pub criteria: &'a Criteria,
    pub vocabulary: &'a Vocabulary,
    // the best offer of each kind in front, the one that leads first
    pub leading: &'a [&'a Dossier],
}

// reads what decides a purchase against its person's own words, as someone who knows how such purchases are regretted. It
// never says which offer is better: it names what they ask for that nothing weighs
#[async_trait]
pub trait Critic: Send + Sync {
    async fn read(&self, decision: &Decision<'_>) -> Result<Vec<Omission>, CriticError>;
}
