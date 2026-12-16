use shopper_domain::judgment::Mark;
use shopper_domain::message::MessageNumber;
use shopper_domain::people::TelegramId;

use crate::chat::{Chat, ChatError, PressId};
use crate::repositories::{CardRepository, JudgmentRepository, PutError, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum PressCardError {
    #[error(transparent)]
    Chat(#[from] ChatError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressed {
    Marked(Mark),
    UnknownCard,
}

// takes a press of ✅ or ❌ as the person's own judgment of the item; the last one pressed stands
pub struct PressCard<'a> {
    cards: &'a dyn CardRepository,
    judgments: &'a dyn JudgmentRepository,
    chat: &'a dyn Chat,
}

impl<'a> PressCard<'a> {
    pub fn new(
        cards: &'a dyn CardRepository,
        judgments: &'a dyn JudgmentRepository,
        chat: &'a dyn Chat,
    ) -> Self {
        Self {
            cards,
            judgments,
            chat,
        }
    }

    pub async fn run(
        &self,
        press: &PressId,
        person: TelegramId,
        number: MessageNumber,
        mark: Mark,
    ) -> Result<Pressed, PressCardError> {
        let Some(card) = self.cards.find(person, number).await? else {
            self.chat.answer_press(press, "I no longer know this card.").await?;
            return Ok(Pressed::UnknownCard);
        };

        while let Some(judgment) = self.judgments.find(card.request(), card.item()).await? {
            let marked = judgment.clone().marked(mark);
            if marked == judgment {
                break;
            }

            match self.judgments.put(&marked).await {
                Ok(()) => break,
                Err(PutError::Outdated(_)) => {}
                Err(PutError::Store(error)) => return Err(error.into()),
            }
        }

        let notice = match mark {
            Mark::Liked => "Noted. I'll tell you if something about it changes.",
            Mark::Disliked => "Noted. I won't show it again.",
        };

        // a press too old to be answered still marks its card
        let answered = self.chat.answer_press(press, notice).await;
        self.chat.mark(&card, mark).await?;
        answered?;

        Ok(Pressed::Marked(mark))
    }
}
