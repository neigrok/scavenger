use maintenance_domain::batch::{Batch, Write};
use maintenance_domain::command::Commands;
use maintenance_domain::conversation::{Conversation, Reading, Wrote};
use maintenance_domain::ids::ClientId;

use crate::chat::{HearError, OperatorChat};
use crate::repositories::{Batches, CommandRepository, CommitError, QuestionRepository};

// what came of the operator's words
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WordsHeard {
    Answered { asker: ClientId },
    Commanded { client: ClientId },
    Helped,
    // words that answer nothing, and that the operator was told why
    Unplaced,
}

// the operator's words: an answer to a question, a command for a client, or something the bot says it can't place
pub struct HearWords<'a> {
    questions: &'a dyn QuestionRepository,
    commands: &'a dyn CommandRepository,
    batches: &'a dyn Batches,
    chat: &'a dyn OperatorChat,
}

impl<'a> HearWords<'a> {
    pub fn new(
        questions: &'a dyn QuestionRepository,
        commands: &'a dyn CommandRepository,
        batches: &'a dyn Batches,
        chat: &'a dyn OperatorChat,
    ) -> Self {
        Self {
            questions,
            commands,
            batches,
            chat,
        }
    }

    pub async fn run(&self, wrote: &Wrote) -> Result<WordsHeard, HearError> {
        loop {
            let replied = match wrote.replying_to() {
                Some(message) => self.questions.shown_as(message).await?,
                None => None,
            };
            let open = self.questions.open_for_words().await?;
            let commands = Commands::new(self.commands.all().await?);

            let reading = Conversation::new(replied.as_ref(), &open, &commands).read(wrote);

            match reading {
                Reading::Answered(answered) => {
                    match self.batches.commit(&answered.batch()).await {
                        Ok(()) => {}
                        // answered at the same time some other way: read again
                        Err(CommitError::OutdatedQuestion(_)) => continue,
                        Err(CommitError::Store(error)) => return Err(error.into()),
                    }

                    // a secret leaves the chat before anything else is done
                    if answered.question().is_secret() {
                        self.chat.wipe(wrote.message()).await?;
                    }
                    self.chat.settle(answered.question(), answered.shown_answer()).await?;

                    return Ok(WordsHeard::Answered {
                        asker: answered.question().asker().clone(),
                    });
                }
                Reading::Commanded(said) => {
                    let mut batch = Batch::new();
                    batch.write(Write::Said(said.clone()));
                    match self.batches.commit(&batch).await {
                        Ok(()) => {}
                        Err(CommitError::OutdatedQuestion(_)) => {
                            unreachable!("a command changes no question")
                        }
                        Err(CommitError::Store(error)) => return Err(error.into()),
                    }

                    return Ok(WordsHeard::Commanded {
                        client: said.to().clone(),
                    });
                }
                Reading::Help => {
                    self.chat.tell(&commands.help()).await?;

                    return Ok(WordsHeard::Helped);
                }
                Reading::UnknownCommand(name) => {
                    let told = format!("I don't know /{name}. I know:\n{}", commands.help());
                    self.chat.tell(&told).await?;

                    return Ok(WordsHeard::Unplaced);
                }
                Reading::Unplaced(unplaced) => {
                    self.chat.tell(&unplaced.to_string()).await?;

                    return Ok(WordsHeard::Unplaced);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use maintenance_domain::command::Command;
    use maintenance_domain::ids::{ChatMessage, CommandName, QuestionKey};
    use maintenance_domain::question::{Form, Question};
    use maintenance_domain::said::What;

    use super::*;
    use crate::questions::ask::Ask;
    use crate::repositories::{CommandRepository, Page, SaidRepository};
    use crate::testing::{FakeChat, MemoryStore};

    #[tokio::test]
    async fn a_secret_reply_is_said_to_its_asker_wiped_from_the_chat_and_a_command_goes_to_its_client()
     {
        let store = MemoryStore::default();
        let chat = FakeChat::default();
        let telegram = ClientId::new("telegram");
        let status = Command::new(
            CommandName::new("status").unwrap(),
            telegram.clone(),
            "says how it is",
        );
        store.put(&telegram, &[status]).await.unwrap();

        let code = Question::new(
            telegram.clone(),
            QuestionKey::new("code-1").unwrap(),
            "The login code?",
            Form::Written { secret: true },
        );
        let asked = Ask::new(&store, &store, &store, &chat).run(code).await.unwrap();
        let shown = asked.shown().unwrap();

        let hear = HearWords::new(&store, &store, &store, &chat);
        let answered =
            hear.run(&Wrote::new(ChatMessage::new(50), "12345", Some(shown))).await.unwrap();
        let again =
            hear.run(&Wrote::new(ChatMessage::new(51), "12345", Some(shown))).await.unwrap();
        let commanded =
            hear.run(&Wrote::new(ChatMessage::new(52), "/status now", None)).await.unwrap();

        let said = store.waiting(&telegram, Page::new(0, 10)).await.unwrap();
        let said = said.iter().map(|said| said.what().clone()).collect::<Vec<_>>();

        assert_eq!(
            answered,
            WordsHeard::Answered {
                asker: telegram.clone()
            }
        );
        assert_eq!(again, WordsHeard::Unplaced);
        assert_eq!(commanded, WordsHeard::Commanded { client: telegram });
        assert_eq!(
            said,
            [
                What::Answer {
                    key: QuestionKey::new("code-1").unwrap(),
                    answer: "12345".to_owned(),
                },
                What::Command {
                    name: CommandName::new("status").unwrap(),
                    words: "now".to_owned(),
                },
            ]
        );
        assert_eq!(*chat.wiped.lock().unwrap(), [ChatMessage::new(50)]);
        assert_eq!(
            *chat.settled.lock().unwrap(),
            [("The login code?".to_owned(), None)]
        );
        assert_eq!(
            *chat.told.lock().unwrap(),
            ["That question can't take your words: it is answered already."]
        );
    }
}
