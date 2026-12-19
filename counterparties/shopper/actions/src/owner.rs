use async_trait::async_trait;
use shopper_domain::people::Person;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the owner can't be asked: {reason}")]
pub struct OwnerError {
    reason: String,
}

impl OwnerError {
    pub fn new(reason: &str) -> Self {
        Self {
            reason: reason.to_owned(),
        }
    }
}

// whoever runs the shopper, who decides whom it serves
#[async_trait]
pub trait Owner: Send + Sync {
    // asked again of the same person, it is the same question, answered once
    async fn ask_to_let_in(&self, person: &Person) -> Result<(), OwnerError>;
}
