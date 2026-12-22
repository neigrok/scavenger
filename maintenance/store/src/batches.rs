use async_trait::async_trait;
use maintenance_actions::repositories::{Batches, CommitError, StoreError};
use maintenance_domain::batch::{Batch, Write};
use sqlx::SqlitePool;

use crate::questions::QuestionStore;
use crate::said::SaidStore;

// writes a batch to the tables it touches, in one transaction
pub struct BatchStore {
    pool: SqlitePool,
}

impl BatchStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl Batches for BatchStore {
    async fn commit(&self, batch: &Batch) -> Result<(), CommitError> {
        if batch.writes().is_empty() {
            return Ok(());
        }

        let failed = |error: sqlx::Error| StoreError::new("keep a batch", &error.to_string());
        let mut transaction = self.pool.begin_with("BEGIN IMMEDIATE").await.map_err(failed)?;

        for write in batch.writes() {
            match write {
                Write::NewQuestion(question) => {
                    QuestionStore::insert(&mut transaction, question).await?
                }
                Write::ChangedQuestion(question) => {
                    QuestionStore::replace(&mut transaction, question).await?
                }
                Write::Said(said) => SaidStore::insert(&mut transaction, said).await?,
            }
        }

        transaction.commit().await.map_err(failed)?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use maintenance_actions::repositories::{
        CommandRepository, Page, QuestionRepository, SaidRepository,
    };
    use maintenance_domain::command::Command;
    use maintenance_domain::ids::{ChatMessage, ClientId, CommandName, QuestionKey, SaidId};
    use maintenance_domain::question::{AskedAgain, Form, Question};
    use maintenance_domain::said::{Said, What};

    use super::*;
    use crate::Database;

    #[tokio::test]
    async fn questions_what_was_said_and_commands_read_back_as_they_were_kept() {
        let folder = tempfile::tempdir().unwrap();
        let database = Database::open(&folder.path().join("maintenance.db")).await.unwrap();
        let questions = database.questions();
        let said = database.said();
        let commands = database.commands();
        let batches = database.batches();
        let shopper = ClientId::new("shopper");
        let telegram = ClientId::new("telegram");

        let access = Question::new(
            shopper.clone(),
            QuestionKey::new("access-100").unwrap(),
            "John Doe asks to use the shopper",
            Form::Chosen {
                choices: vec!["Let in".to_owned(), "Turn away".to_owned()],
            },
        );
        let code = Question::new(
            telegram.clone(),
            QuestionKey::new("code-1").unwrap(),
            "The login code?",
            Form::Written { secret: true },
        )
        .shown_as(ChatMessage::new(20));
        let mut asked = Batch::new();
        asked.write(Write::NewQuestion(access.clone()));
        asked.write(Write::NewQuestion(code.clone()));
        asked.write(Write::NewQuestion(
            access.clone().shown_as(ChatMessage::new(99)),
        ));
        batches.commit(&asked).await.unwrap();

        let shown = access.clone().shown_as(ChatMessage::new(10));
        let answered = shown.clone().answered_by(0).unwrap();
        let mut showing = Batch::new();
        showing.write(Write::ChangedQuestion(shown.clone()));
        batches.commit(&showing).await.unwrap();
        batches.commit(&answered.batch()).await.unwrap();
        let outdated = batches.commit(&showing).await;

        let status = Said::new(
            SaidId::commanded(ChatMessage::new(30)),
            telegram.clone(),
            What::Command {
                name: CommandName::new("status").unwrap(),
                words: String::new(),
            },
        );
        let mut commanded = Batch::new();
        commanded.write(Write::Said(status.clone()));
        commanded.write(Write::Said(status.clone()));
        batches.commit(&commanded).await.unwrap();

        let search = Command::new(
            CommandName::new("search").unwrap(),
            telegram.clone(),
            "finds posts",
        );
        commands.put(&telegram, std::slice::from_ref(&search)).await.unwrap();

        assert_eq!(
            questions.find(access.id()).await.unwrap(),
            Some(answered.question().clone())
        );
        assert_eq!(
            questions.shown_as(ChatMessage::new(20)).await.unwrap(),
            Some(code.clone())
        );
        assert_eq!(questions.open_for_words().await.unwrap(), [code]);
        assert_eq!(outdated, Err(CommitError::OutdatedQuestion(access.id())));
        assert_eq!(
            said.waiting(&shopper, Page::new(0, 10)).await.unwrap(),
            [answered.said().clone()]
        );
        assert_eq!(
            said.waiting(&telegram, Page::new(0, 10)).await.unwrap(),
            std::slice::from_ref(&status)
        );

        let found = said.find(status.id()).await.unwrap();
        said.forget(&telegram, status.id()).await.unwrap();
        said.forget(&telegram, status.id()).await.unwrap();

        let reworded = Question::new(
            shopper,
            access.key().clone(),
            "John Doe asks again",
            access.form().clone(),
        );
        let AskedAgain::Anew(anew) = answered.question().asked_again(&reworded, None) else {
            unreachable!("its answer was read");
        };
        let mut asking = Batch::new();
        asking.write(Write::ChangedQuestion(anew.clone()));
        batches.commit(&asking).await.unwrap();

        assert_eq!(found, Some(status.clone()));
        assert_eq!(said.find(status.id()).await.unwrap(), None);
        assert_eq!(questions.find(access.id()).await.unwrap(), Some(anew));

        assert_eq!(said.waiting(&telegram, Page::new(0, 10)).await.unwrap(), []);
        assert_eq!(commands.all().await.unwrap(), [search]);
    }
}
