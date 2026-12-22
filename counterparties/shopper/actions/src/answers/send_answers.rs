use counterparty::placing::port::Broker;
use shopper_domain::answer::{Answer, Delivery, Showing};
use shopper_domain::people::Person;
use tracing::warn;

use crate::chat::{Chat, ChatError};
use crate::findings::Findings;
use crate::repositories::{AnswerRepository, StoreError, TaskShowingRepository};
use crate::tasks::TaskTables;

#[derive(Debug, thiserror::Error)]
pub enum SendAnswersError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Chat(#[from] ChatError),
}

// sends a person the answers kept for them, oldest first: a reaction on the message answered, in place of the one it
// was seen with, then the words, then each listing it shows. What went out is kept as it goes, so a stop repeats none.
// What the bot can't send now waits, with all after it, and what the chat refuses for good is passed
pub struct SendAnswers<'a> {
    answers: &'a dyn AnswerRepository,
    tables: TaskTables<'a>,
    showings: &'a dyn TaskShowingRepository,
    broker: &'a dyn Broker,
    chat: &'a dyn Chat,
}

impl<'a> SendAnswers<'a> {
    pub fn new(
        answers: &'a dyn AnswerRepository,
        tables: TaskTables<'a>,
        showings: &'a dyn TaskShowingRepository,
        broker: &'a dyn Broker,
        chat: &'a dyn Chat,
    ) -> Self {
        Self {
            answers,
            tables,
            showings,
            broker,
            chat,
        }
    }

    pub async fn run(&self, person: &Person) -> Result<Vec<Answer>, SendAnswersError> {
        let undelivered = self.answers.undelivered(person.telegram()).await?;
        let mut sent = Vec::new();

        for answer in undelivered {
            let mut answer = match answer.delivery() {
                Delivery::Unsent => {
                    let spoken = self.speak(person, answer).await?;
                    self.answers.put(&spoken).await?;
                    spoken
                }
                Delivery::Sent(_) | Delivery::Refused => answer,
            };

            for showing in answer.showings().to_vec() {
                self.show(person, showing).await?;
                answer = answer.shown(showing);
                self.answers.put(&answer).await?;
            }

            match answer.delivery() {
                Delivery::Sent(_) => sent.push(answer),
                Delivery::Refused => {}
                Delivery::Unsent => unreachable!("an answer spoken is sent or refused"),
            }
        }

        Ok(sent)
    }

    async fn speak(&self, person: &Person, answer: Answer) -> Result<Answer, ChatError> {
        if let Some(reaction) = answer.reaction() {
            match self.chat.react(answer.answering(), reaction).await {
                Ok(()) => {}
                Err(error @ ChatError::Refused { .. }) => {
                    warn!(person = person.name(), %error, "a reaction is given up");
                    if !answer.has_words() && answer.showings().is_empty() {
                        return Ok(answer.refused());
                    }
                }
                Err(error @ (ChatError::Unavailable { .. } | ChatError::Flooded { .. })) => {
                    return Err(error);
                }
            }
        }

        if !answer.has_words() {
            return Ok(answer.sent(None));
        }

        match self.chat.reply(person.telegram(), answer.text(), answer.answering()).await {
            Ok(message) => Ok(answer.sent(Some(message))),
            Err(error @ ChatError::Refused { .. }) => {
                warn!(person = person.name(), %error, "an answer is given up, and the next one is sent");
                Ok(answer.refused())
            }
            Err(error @ (ChatError::Unavailable { .. } | ChatError::Flooded { .. })) => Err(error),
        }
    }

    // a listing that can't be shown any more is passed, and one whose photo can't be had goes without it
    async fn show(&self, person: &Person, showing: Showing) -> Result<(), SendAnswersError> {
        let (id, number) = match showing {
            Showing::Pick(id, number) | Showing::Listing(id, number) => (id, number),
        };
        let task = self.tables.tasks.find(id).await?;
        let listing = self.tables.listings.find(id, number).await?;
        let (Some(task), Some(listing)) = (task, listing) else {
            warn!(task = %id, listing = number.value(), "a listing to show is gone");
            return Ok(());
        };

        let photo = match Findings::new(self.broker).photo(listing.place()).await {
            Ok(photo) => photo,
            Err(error) => {
                warn!(task = %id, listing = number.value(), %error, "a listing is shown without its photo");
                None
            }
        };

        let shown = match showing {
            Showing::Pick(..) => {
                let reports = self.tables.reports.by_task(id).await?;
                let picks = reports.iter().rev().filter_map(|report| report.body().picks());
                let mut picks =
                    picks.filter(|picks| picks.picks().iter().any(|pick| pick.listing() == number));
                let Some(picks) = picks.next() else {
                    warn!(task = %id, listing = number.value(), "a pick to show was never reported");
                    return Ok(());
                };

                self.chat.show_task_pick(&task, picks, &listing, photo.as_ref()).await
            }
            Showing::Listing(..) => {
                self.chat.show_task_listing(&task, &listing, photo.as_ref()).await
            }
        };

        match shown {
            Ok(shown) => Ok(self.showings.put(&shown).await?),
            Err(error @ ChatError::Refused { .. }) => {
                warn!(person = person.name(), %error, "a listing is given up, and the next one is shown");
                Ok(())
            }
            Err(error @ (ChatError::Unavailable { .. } | ChatError::Flooded { .. })) => {
                Err(error.into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use counterparty::placing::ids::ClientId;
    use counterparty::placing::port::Connection;
    use counterparty::placing::testing::FakeBroker;
    use shopper_domain::answer::Reaction;
    use shopper_domain::batch::{Batch, Write};
    use shopper_domain::listing::{FindingPlace, ItemId, Listing, ListingNumber};
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::people::TelegramId;
    use shopper_domain::search::{CounterpartyId, OrderId};
    use shopper_domain::task::{Task, TaskId};
    use uuid::Uuid;

    use super::*;
    use crate::repositories::Batches;
    use crate::testing::{FakeChat, FakeErrands};

    #[tokio::test]
    async fn an_answer_reacts_speaks_then_shows_and_what_went_out_is_not_repeated_after_a_failure()
    {
        let john = Person::new("John Doe", TelegramId::new(100));
        let store = FakeErrands::new();
        let chat = FakeChat::new();
        let connection = Connection::new(
            "http://broker.test/".parse().unwrap(),
            ClientId::new("shopper".to_owned()),
        );
        let broker = FakeBroker::new(connection, Vec::new());
        let tables = TaskTables::new(&store, &store, &store, &store, &store);
        let send = SendAnswers::new(&store, tables, &store, &broker, &chat);
        let message = |number| {
            MessageId::new(
                TelegramId::new(1),
                john.telegram(),
                MessageNumber::new(number),
            )
        };

        let task = Task::new(
            TaskId::new(Uuid::from_u128(1)),
            john.telegram(),
            "A sofa",
            "Grey",
            message(1),
        );
        let dubizzle = CounterpartyId::new("dubizzle");
        let order = OrderId::new(Uuid::from_u128(2));
        let mut batch = Batch::new();
        batch.write(Write::NewTask(task.clone()));
        for (number, title) in [(1, "Grey sofa"), (2, "Blue sofa")] {
            let place = FindingPlace::new(order, u64::from(number));
            batch.write(Write::Listing(Listing::new(
                task.id(),
                ListingNumber::new(number),
                ItemId::found(&dubizzle, None, place),
                dubizzle.clone(),
                place,
                title,
                None,
            )));
        }
        let shown = |number| Showing::Listing(task.id(), ListingNumber::new(number));
        batch.write(Write::Answer(Answer::new(message(1), "Which sofa?")));
        batch.write(Write::Answer(
            Answer::new(message(2), "").with_reaction(Some(Reaction::Glad)),
        ));
        batch.write(Write::Answer(
            Answer::new(message(3), "Two would do")
                .with_reaction(Some(Reaction::Done))
                .with_showings(vec![shown(1), shown(9), shown(2)]),
        ));
        store.commit(&batch).await.unwrap();

        chat.fail_next(ChatError::Unavailable {
            doing: "say a line".to_owned(),
            reason: "Telegram is away".to_owned(),
        })
        .await;
        chat.fail_next(ChatError::Refused {
            doing: "say a line".to_owned(),
            reason: "too long".to_owned(),
        })
        .await;
        let away = send.run(&john).await.map_err(|error| error.to_string());
        let sent = send.run(&john).await.unwrap();
        let again = send.run(&john).await.unwrap();

        let sent = sent.iter().map(|answer| (answer.text(), answer.delivery())).collect::<Vec<_>>();
        assert_eq!(
            away,
            Err("the bot can't say a line: Telegram is away".to_owned())
        );
        assert_eq!(
            sent,
            [
                ("", Delivery::Sent(None)),
                ("Two would do", Delivery::Sent(Some(message(501)))),
            ]
        );
        assert_eq!(again, []);
        assert_eq!(
            chat.done().await,
            [
                "❤ on 2 of 100",
                "👌 on 3 of 100",
                "to 100 (reply to 3): Two would do",
                "to 100: listing Grey sofa (no photo)",
                "to 100: listing Blue sofa (no photo)",
            ]
        );
    }
}
