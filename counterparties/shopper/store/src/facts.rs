use async_trait::async_trait;
use shopper_actions::repositories::{CommitError, FactRepository, StoreError};
use shopper_domain::memory::Fact;
use shopper_domain::people::TelegramId;
use sqlx::{SqliteConnection, SqlitePool};

use crate::documents::{milliseconds, time};

pub struct FactStore {
    pool: SqlitePool,
}

impl FactStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn remember(
        connection: &mut SqliteConnection,
        fact: &Fact,
    ) -> Result<(), CommitError> {
        sqlx::query(
            "INSERT INTO facts (person, text, noted_at) VALUES (?, ?, ?) \
             ON CONFLICT (person, text) DO UPDATE SET noted_at = excluded.noted_at",
        )
        .bind(fact.person().value())
        .bind(fact.text())
        .bind(milliseconds(fact.noted_at()))
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a fact", &error.to_string()))?;

        Ok(())
    }

    pub async fn forget(
        connection: &mut SqliteConnection,
        person: TelegramId,
        text: &str,
    ) -> Result<(), CommitError> {
        sqlx::query("DELETE FROM facts WHERE person = ? AND text = ?")
            .bind(person.value())
            .bind(text)
            .execute(connection)
            .await
            .map_err(|error| StoreError::new("forget a fact", &error.to_string()))?;

        Ok(())
    }
}

#[derive(sqlx::FromRow)]
struct FactRow {
    person: i64,
    text: String,
    noted_at: i64,
}

impl FactRow {
    fn fact(self) -> Result<Fact, StoreError> {
        Ok(Fact::new(
            TelegramId::new(self.person),
            &self.text,
            time(self.noted_at)?,
        ))
    }
}

#[async_trait]
impl FactRepository for FactStore {
    async fn facts(&self, person: TelegramId) -> Result<Vec<Fact>, StoreError> {
        let rows = sqlx::query_as::<_, FactRow>(
            "SELECT person, text, noted_at FROM facts WHERE person = ? ORDER BY noted_at, text",
        )
        .bind(person.value())
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read a person's facts", &error.to_string()))?;

        rows.into_iter().map(FactRow::fact).collect()
    }
}

#[cfg(test)]
mod tests {
    use shopper_actions::repositories::Batches;
    use shopper_domain::batch::{Batch, Write};
    use shopper_domain::memory::Fact;
    use time::macros::datetime;

    use super::*;
    use crate::Database;

    #[tokio::test]
    async fn facts_are_noted_and_forgotten_for_each_person_alone() {
        let folder = tempfile::tempdir().unwrap();
        let database = Database::open(&folder.path().join("shopper.db")).await.unwrap();
        let facts = database.facts();
        let batches = database.batches();
        let john = TelegramId::new(100);
        let jane = TelegramId::new(200);
        let noted = datetime!(2026-12-20 9:00 UTC);

        let mut batch = Batch::new();
        batch.write(Write::RememberedFact(Fact::new(
            john,
            "a family with a small child",
            noted,
        )));
        batch.write(Write::RememberedFact(Fact::new(
            jane,
            "lives in Abu Dhabi",
            noted,
        )));
        batches.commit(&batch).await.unwrap();
        let mut batch = Batch::new();
        batch.write(Write::ForgottenFact {
            person: john,
            text: "a family with a small child".to_owned(),
        });
        batches.commit(&batch).await.unwrap();

        let texts = |facts: Vec<Fact>| {
            facts
                .into_iter()
                .map(|fact| (fact.person(), fact.text().to_owned()))
                .collect::<Vec<_>>()
        };
        assert_eq!(texts(facts.facts(john).await.unwrap()), []);
        assert_eq!(
            texts(facts.facts(jane).await.unwrap()),
            [(jane, "lives in Abu Dhabi".to_owned())]
        );
    }
}
