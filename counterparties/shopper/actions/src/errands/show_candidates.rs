use counterparty::placing::port::{Broker, BrokerError};
use shopper_domain::candidate::CandidateNumber;
use shopper_domain::errand::{Errand, ErrandId};
use shopper_domain::people::TelegramId;
use shopper_domain::showing::Showing;

use crate::chat::{Chat, ChatError};
use crate::findings::Findings;
use crate::repositories::{ErrandRepository, ShowingRepository, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum ShowCandidatesError {
    #[error("they have no errand {0}")]
    Unknown(ErrandId),
    #[error("errand {errand} has no candidate {}: it has {found}", .number.value())]
    UnknownCandidate {
        errand: ErrandId,
        number: CandidateNumber,
        found: usize,
    },
    #[error(
        "it takes from 1 to {} candidates at once, and was given {given}",
        ShowCandidates::MOST
    )]
    Count { given: usize },
    #[error(transparent)]
    Broker(#[from] BrokerError),
    #[error(transparent)]
    Chat(#[from] ChatError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// shows a person some of what an errand found, as it is, in one message
pub struct ShowCandidates<'a> {
    errands: &'a dyn ErrandRepository,
    showings: &'a dyn ShowingRepository,
    broker: &'a dyn Broker,
    chat: &'a dyn Chat,
}

impl<'a> ShowCandidates<'a> {
    pub const MOST: usize = 10;

    pub fn new(
        errands: &'a dyn ErrandRepository,
        showings: &'a dyn ShowingRepository,
        broker: &'a dyn Broker,
        chat: &'a dyn Chat,
    ) -> Self {
        Self {
            errands,
            showings,
            broker,
            chat,
        }
    }

    pub async fn run(
        &self,
        person: TelegramId,
        id: ErrandId,
        numbers: &[CandidateNumber],
    ) -> Result<Errand, ShowCandidatesError> {
        if numbers.is_empty() || numbers.len() > Self::MOST {
            return Err(ShowCandidatesError::Count {
                given: numbers.len(),
            });
        }

        let errand = self.errands.find(id).await?;
        let Some(errand) = errand.filter(|errand| errand.person() == person) else {
            return Err(ShowCandidatesError::Unknown(id));
        };
        let candidates = numbers
            .iter()
            .map(|number| {
                errand.candidate(*number).ok_or(ShowCandidatesError::UnknownCandidate {
                    errand: id,
                    number: *number,
                    found: errand.candidates().len(),
                })
            })
            .collect::<Result<Vec<_>, _>>()?;

        let photos = Findings::new(self.broker).photos(&candidates).await?;
        let message = self.chat.show_candidates(person, &candidates, &photos).await?;

        let showing = Showing::new(message, id, numbers.to_vec());
        self.showings.add(&showing).await?;

        Ok(errand)
    }
}
