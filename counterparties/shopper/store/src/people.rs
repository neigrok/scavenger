use async_trait::async_trait;
use shopper_actions::repositories::{CommitError, PersonRepository, StoreError};
use shopper_domain::people::{Access, Person, TelegramId};
use sqlx::{SqliteConnection, SqlitePool};

pub struct PersonStore {
    pool: SqlitePool,
}

#[derive(sqlx::FromRow)]
struct PersonRow {
    telegram: i64,
    name: String,
    username: Option<String>,
    access: String,
    greeting: Option<String>,
    version: i64,
}

impl PersonRow {
    fn new(person: &Person) -> Self {
        let access = match person.access() {
            Access::Asked => "asked",
            Access::LetIn => "let_in",
            Access::TurnedAway => "turned_away",
        };

        Self {
            telegram: person.telegram().value(),
            name: person.name().to_owned(),
            username: person.username().map(str::to_owned),
            access: access.to_owned(),
            greeting: person.greeting().map(str::to_owned),
            version: i64::from(person.version()),
        }
    }
}

impl TryFrom<PersonRow> for Person {
    type Error = StoreError;

    // named by their name alone: a person's Telegram id stays out of the logs
    fn try_from(row: PersonRow) -> Result<Self, StoreError> {
        let unread = |reason: String| StoreError::new(&format!("read {}", row.name), &reason);

        let access = match row.access.as_str() {
            "asked" => Access::Asked,
            "let_in" => Access::LetIn,
            "turned_away" => Access::TurnedAway,
            other => return Err(unread(format!("their access {other:?} is none known"))),
        };
        let version = u32::try_from(row.version).map_err(|error| {
            unread(format!(
                "their version {} doesn't fit: {error}",
                row.version
            ))
        })?;

        Ok(Person::restored(
            TelegramId::new(row.telegram),
            &row.name,
            row.username.as_deref(),
            access,
            row.greeting.as_deref(),
            version,
        ))
    }
}

impl PersonStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    // someone known before is left as they were
    pub async fn insert(
        connection: &mut SqliteConnection,
        person: &Person,
    ) -> Result<(), CommitError> {
        let row = PersonRow::new(person);

        sqlx::query(
            "INSERT INTO people (telegram, name, username, access, greeting, version) VALUES (?, ?, ?, ?, ?, ?) \
             ON CONFLICT (telegram) DO NOTHING",
        )
        .bind(row.telegram)
        .bind(row.name)
        .bind(row.username)
        .bind(row.access)
        .bind(row.greeting)
        .bind(row.version)
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep someone new", &error.to_string()))?;

        Ok(())
    }

    pub async fn replace(
        connection: &mut SqliteConnection,
        person: &Person,
    ) -> Result<(), CommitError> {
        let row = PersonRow::new(person);

        let replaced = sqlx::query(
            "UPDATE people SET name = ?, access = ?, version = ? WHERE telegram = ? AND version = ?",
        )
        .bind(row.name)
        .bind(row.access)
        .bind(row.version)
        .bind(row.telegram)
        .bind(row.version - 1)
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a changed person", &error.to_string()))?;

        match replaced.rows_affected() {
            0 => Err(CommitError::OutdatedPerson(person.telegram())),
            _ => Ok(()),
        }
    }
}

#[async_trait]
impl PersonRepository for PersonStore {
    async fn find(&self, telegram: TelegramId) -> Result<Option<Person>, StoreError> {
        let row = sqlx::query_as::<_, PersonRow>("SELECT * FROM people WHERE telegram = ?")
            .bind(telegram.value())
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| StoreError::new("find a person", &error.to_string()))?;

        row.map(Person::try_from).transpose()
    }

    async fn let_in(&self) -> Result<Vec<Person>, StoreError> {
        let rows = sqlx::query_as::<_, PersonRow>(
            "SELECT * FROM people WHERE access = 'let_in' ORDER BY name",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("find the people let in", &error.to_string()))?;

        rows.into_iter().map(Person::try_from).collect()
    }

    async fn waiting(&self) -> Result<Vec<Person>, StoreError> {
        let rows = sqlx::query_as::<_, PersonRow>(
            "SELECT * FROM people WHERE access = 'asked' ORDER BY name",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| {
            StoreError::new("find the people waiting to be let in", &error.to_string())
        })?;

        rows.into_iter().map(Person::try_from).collect()
    }
}

#[cfg(test)]
mod tests {
    use shopper_actions::repositories::Batches;
    use shopper_domain::batch::{Batch, Write};
    use shopper_domain::people::Verdict;

    use super::*;
    use crate::Database;

    #[tokio::test]
    async fn someone_who_asked_reads_back_as_kept_and_is_judged_only_over_the_version_read() {
        let folder = tempfile::tempdir().unwrap();
        let database = Database::open(&folder.path().join("shopper.db")).await.unwrap();
        let people = database.people();
        let batches = database.batches();

        let asking = Person::asking(
            TelegramId::new(300),
            "Jane Roe",
            Some("janeroe"),
            Some("Hello"),
        );
        let mut asked = Batch::new();
        asked.write(Write::NewPerson(asking.clone()));
        asked.write(Write::NewPerson(Person::new(
            "John Doe",
            TelegramId::new(100),
        )));
        batches.commit(&asked).await.unwrap();
        batches.commit(&asked).await.unwrap();
        let waiting = people.waiting().await.unwrap();

        let mut judged = Batch::new();
        judged.write(Write::ChangedPerson(
            asking.clone().judged(Verdict::LetIn).unwrap(),
        ));
        batches.commit(&judged).await.unwrap();
        let outdated = batches.commit(&judged).await;

        let kept = people.find(TelegramId::new(300)).await.unwrap();
        let let_in = people.let_in().await.unwrap();
        let let_in = let_in.iter().map(Person::name).collect::<Vec<_>>();
        let still_waiting = people.waiting().await.unwrap();

        assert_eq!(kept, Some(asking.clone().judged(Verdict::LetIn).unwrap()));
        assert_eq!(
            outdated,
            Err(CommitError::OutdatedPerson(TelegramId::new(300)))
        );
        assert_eq!(let_in, ["Jane Roe", "John Doe"]);
        assert_eq!(waiting, [asking]);
        assert_eq!(still_waiting, []);
    }
}
