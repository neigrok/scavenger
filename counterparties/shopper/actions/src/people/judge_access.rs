use shopper_domain::batch::{Batch, Write};
use shopper_domain::people::{Access, AccessError, Person, TelegramId, Verdict};

use crate::chat::{Chat, ChatError};
use crate::repositories::{Batches, CommitError, PersonRepository, StoreError};

// what came of the owner's answer to someone who asked to be let in
#[derive(Debug, PartialEq, Eq)]
pub enum Judged {
    // kept, and the person told of it unless their chat failed
    Done {
        person: Person,
        told: Result<(), ChatError>,
    },
    // judged before, or let in by the config meanwhile
    NotAsked(AccessError),
    Unknown,
}

// the owner's answer is kept, and the person told: let in, what they wrote is answered next
pub struct JudgeAccess<'a> {
    people: &'a dyn PersonRepository,
    batches: &'a dyn Batches,
    chat: &'a dyn Chat,
}

impl<'a> JudgeAccess<'a> {
    pub fn new(
        people: &'a dyn PersonRepository,
        batches: &'a dyn Batches,
        chat: &'a dyn Chat,
    ) -> Self {
        Self {
            people,
            batches,
            chat,
        }
    }

    pub async fn run(&self, telegram: TelegramId, verdict: Verdict) -> Result<Judged, StoreError> {
        let person = loop {
            let Some(person) = self.people.find(telegram).await? else {
                return Ok(Judged::Unknown);
            };
            let judged = match person.judged(verdict) {
                Ok(judged) => judged,
                Err(error) => return Ok(Judged::NotAsked(error)),
            };

            let mut batch = Batch::new();
            batch.write(Write::ChangedPerson(judged.clone()));
            match self.batches.commit(&batch).await {
                Ok(()) => break judged,
                Err(CommitError::OutdatedPerson(_)) => continue,
                Err(
                    CommitError::OutdatedSession(_)
                    | CommitError::OutdatedTask(_)
                    | CommitError::OutdatedSearch(_)
                    | CommitError::OutdatedWatch(_)
                    | CommitError::OutdatedPurchase(_)
                    | CommitError::OutdatedChoice(_)
                    | CommitError::OutdatedKind(_)
                    | CommitError::KeptMessage(_),
                ) => {
                    unreachable!("a batch of a person holds no other entity")
                }
                Err(CommitError::Store(error)) => return Err(error),
            }
        };

        let told = match person.access() {
            Access::LetIn => "My owner let you in. I'm reading what you wrote.",
            Access::TurnedAway => "My owner didn't let you in, so I can't help you. Sorry.",
            Access::Asked => unreachable!("a judged person asks no more"),
        };
        let told = self.chat.say(telegram, told).await.map(|_| ());

        Ok(Judged::Done { person, told })
    }
}
