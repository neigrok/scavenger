use async_trait::async_trait;
use shopper_actions::repositories::{CommitError, EntryRepository, StoreError};
use shopper_domain::entry::{ClearAt, Entry, EntryNumber, EntryRole};
use shopper_domain::session::SessionId;
use sqlx::{SqliteConnection, SqlitePool};

pub struct EntryStore {
    pool: SqlitePool,
}

impl EntryStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn insert(
        connection: &mut SqliteConnection,
        entry: &Entry,
    ) -> Result<(), CommitError> {
        sqlx::query(
            "INSERT INTO entries (session, chapter, number, role, blocks, clear_at) \
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(entry.session().to_string())
        .bind(entry.chapter())
        .bind(entry.number().value())
        .bind(entry.role().as_str())
        .bind(entry.blocks())
        .bind(entry.clear_at().map(ClearAt::as_str))
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep an entry", &error.to_string()))?;

        Ok(())
    }
}

#[derive(sqlx::FromRow)]
struct EntryRow {
    session: String,
    chapter: u32,
    number: u32,
    role: String,
    blocks: String,
    clear_at: Option<String>,
}

impl EntryRow {
    fn entry(self) -> Result<Entry, StoreError> {
        let unreadable = |reason: String| StoreError::new("read an entry", &reason);
        let session = SessionId::parse(&self.session)
            .ok_or_else(|| unreadable(format!("its session {:?} is none known", self.session)))?;
        let role = EntryRole::parse(&self.role)
            .ok_or_else(|| unreadable(format!("its role {:?} is none known", self.role)))?;
        let clear_at = match self.clear_at.as_deref() {
            None => None,
            Some(text) => Some(
                ClearAt::parse(text)
                    .ok_or_else(|| unreadable(format!("its clear_at {text:?} is none known")))?,
            ),
        };

        Ok(Entry::restored(
            session,
            self.chapter,
            EntryNumber::new(self.number),
            role,
            self.blocks,
            clear_at,
        ))
    }
}

#[async_trait]
impl EntryRepository for EntryStore {
    async fn chapter(&self, session: SessionId, chapter: u32) -> Result<Vec<Entry>, StoreError> {
        let rows = sqlx::query_as::<_, EntryRow>(
            "SELECT session, chapter, number, role, blocks, clear_at FROM entries \
             WHERE session = ? AND chapter = ? ORDER BY number",
        )
        .bind(session.to_string())
        .bind(chapter)
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read a chapter", &error.to_string()))?;

        rows.into_iter().map(EntryRow::entry).collect()
    }

    async fn by_session(&self, session: SessionId) -> Result<Vec<Entry>, StoreError> {
        let rows = sqlx::query_as::<_, EntryRow>(
            "SELECT session, chapter, number, role, blocks, clear_at FROM entries \
             WHERE session = ? ORDER BY number",
        )
        .bind(session.to_string())
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read a session's entries", &error.to_string()))?;

        rows.into_iter().map(EntryRow::entry).collect()
    }

    async fn next_number(&self, session: SessionId) -> Result<EntryNumber, StoreError> {
        let number: Option<u32> =
            sqlx::query_scalar("SELECT MAX(number) FROM entries WHERE session = ?")
                .bind(session.to_string())
                .fetch_one(&self.pool)
                .await
                .map_err(|error| {
                    StoreError::new("read the next entry number", &error.to_string())
                })?;

        Ok(EntryNumber::new(number.unwrap_or(0) + 1))
    }
}

#[cfg(test)]
mod tests {
    use shopper_actions::repositories::Batches;
    use shopper_domain::batch::{Batch, Write};
    use shopper_domain::entry::{ClearAt, Entry, EntryNumber, EntryRole};
    use shopper_domain::people::TelegramId;
    use shopper_domain::session::Session;

    use super::*;
    use crate::Database;

    #[tokio::test]
    async fn a_sessions_entries_are_kept_by_number_with_the_blocks_as_they_were() {
        let folder = tempfile::tempdir().unwrap();
        let database = Database::open(&folder.path().join("shopper.db")).await.unwrap();
        let entries = database.entries();
        let batches = database.batches();
        let john = TelegramId::new(100);
        let id = SessionId::chat(john);
        let session = Session::new_chat(john, "edition");
        let mut batch = Batch::new();
        batch.write(Write::NewSession(session.clone()));
        batches.commit(&batch).await.unwrap();

        let first = Entry::new(
            id,
            1,
            EntryNumber::new(1),
            EntryRole::User,
            r#"[{"type":"text","text":"Hi"}]"#,
        );
        let second = Entry::new(
            id,
            1,
            EntryNumber::new(2),
            EntryRole::System,
            r#"[{"type":"text","text":"It is 10:00."}]"#,
        )
        .with_clear_at(Some(ClearAt::NextUserMessage));
        let mut batch = Batch::new();
        batch.write(Write::Entry(first.clone()));
        batch.write(Write::Entry(second.clone()));
        batch.write(Write::ChangedSession(session.next_version()));
        batches.commit(&batch).await.unwrap();

        assert_eq!(entries.chapter(id, 1).await.unwrap(), [first, second]);
        assert_eq!(entries.next_number(id).await.unwrap(), EntryNumber::new(3));
    }
}
