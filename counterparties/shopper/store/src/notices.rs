use async_trait::async_trait;
use shopper_actions::repositories::{CommitError, NoticeRepository, StoreError};
use shopper_domain::notice::{NewNotice, Notice, NoticeId, NoticeKind};
use shopper_domain::session::{SessionId, TurnId};
use shopper_domain::task::TaskId;
use sqlx::{SqliteConnection, SqlitePool};
use uuid::Uuid;

use crate::documents::{milliseconds, time};

pub struct NoticeStore {
    pool: SqlitePool,
}

impl NoticeStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn insert(
        connection: &mut SqliteConnection,
        notice: &NewNotice,
    ) -> Result<(), CommitError> {
        sqlx::query(
            "INSERT INTO notices (session, text, kind, task, wakes, turn, kept_at) \
             VALUES (?, ?, ?, ?, ?, NULL, ?)",
        )
        .bind(notice.session().to_string())
        .bind(notice.text())
        .bind(notice.kind().as_str())
        .bind(notice.task().map(|task| task.to_string()))
        .bind(if notice.wakes() { 1_i64 } else { 0_i64 })
        .bind(milliseconds(notice.kept_at()))
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a notice", &error.to_string()))?;

        Ok(())
    }

    pub async fn take(
        connection: &mut SqliteConnection,
        notice: &Notice,
    ) -> Result<(), CommitError> {
        sqlx::query("UPDATE notices SET turn = ? WHERE id = ? AND turn IS NULL")
            .bind(notice.turn().map(|turn| turn.uuid().to_string()))
            .bind(notice.id().value())
            .execute(connection)
            .await
            .map_err(|error| StoreError::new("take a notice", &error.to_string()))?;

        Ok(())
    }
}

#[derive(sqlx::FromRow)]
struct NoticeRow {
    id: i64,
    session: String,
    text: String,
    kind: String,
    task: Option<String>,
    wakes: i64,
    turn: Option<String>,
    kept_at: i64,
}

impl NoticeRow {
    fn notice(self) -> Result<Notice, StoreError> {
        let unreadable = |reason: String| StoreError::new("read a notice", &reason);
        let session = SessionId::parse(&self.session)
            .ok_or_else(|| unreadable(format!("its session {:?} is none known", self.session)))?;
        let turn = self
            .turn
            .as_deref()
            .map(|turn| {
                Uuid::parse_str(turn)
                    .map(TurnId::new)
                    .map_err(|error| unreadable(format!("its turn doesn't read: {error}")))
            })
            .transpose()?;

        let kind = NoticeKind::parse(&self.kind)
            .ok_or_else(|| unreadable(format!("its kind {:?} is none known", self.kind)))?;
        let task = self
            .task
            .as_deref()
            .map(|task| {
                Uuid::parse_str(task)
                    .map(TaskId::new)
                    .map_err(|error| unreadable(format!("its task doesn't read: {error}")))
            })
            .transpose()?;

        Ok(Notice::restored(
            NoticeId::new(self.id),
            session,
            &self.text,
            kind,
            task,
            self.wakes != 0,
            turn,
            time(self.kept_at)?,
        ))
    }
}

#[async_trait]
impl NoticeRepository for NoticeStore {
    async fn untaken(&self, session: SessionId) -> Result<Vec<Notice>, StoreError> {
        let rows = sqlx::query_as::<_, NoticeRow>(
            "SELECT id, session, text, kind, task, wakes, turn, kept_at FROM notices \
             WHERE session = ? AND turn IS NULL ORDER BY kept_at, id",
        )
        .bind(session.to_string())
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read a session's notices", &error.to_string()))?;

        rows.into_iter().map(NoticeRow::notice).collect()
    }

    async fn told(&self, session: SessionId) -> Result<Vec<Notice>, StoreError> {
        let rows = sqlx::query_as::<_, NoticeRow>(
            "SELECT id, session, text, kind, task, wakes, turn, kept_at FROM notices \
             WHERE session = ? AND kind = ? ORDER BY kept_at, id",
        )
        .bind(session.to_string())
        .bind(NoticeKind::Words.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read what a session was told", &error.to_string()))?;

        rows.into_iter().map(NoticeRow::notice).collect()
    }
}

#[cfg(test)]
mod tests {
    use shopper_actions::repositories::Batches;
    use shopper_domain::batch::{Batch, Write};
    use shopper_domain::notice::NewNotice;
    use shopper_domain::people::TelegramId;
    use shopper_domain::session::{Session, SessionId, TurnId};
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;
    use crate::Database;

    #[tokio::test]
    async fn notices_wait_untaken_and_leave_once_a_turn_takes_them() {
        let folder = tempfile::tempdir().unwrap();
        let database = Database::open(&folder.path().join("shopper.db")).await.unwrap();
        let notices = database.notices();
        let batches = database.batches();
        let john = TelegramId::new(100);
        let id = SessionId::chat(john);
        let session = Session::new_chat(john, "edition");
        let mut batch = Batch::new();
        batch.write(Write::NewSession(session));
        batch.write(Write::Notice(NewNotice::new(
            id,
            "How much is a BYD Han?",
            true,
            datetime!(2026-12-22 10:00 UTC),
        )));
        batch.write(Write::Notice(NewNotice::new(
            id,
            "And a used one?",
            false,
            datetime!(2026-12-22 10:00:01 UTC),
        )));
        batches.commit(&batch).await.unwrap();

        let waiting = notices.untaken(id).await.unwrap();
        let first = waiting[0].clone().taken(TurnId::new(Uuid::from_u128(1)));
        let mut batch = Batch::new();
        batch.write(Write::TakenNotice(first));
        batches.commit(&batch).await.unwrap();

        let waiting = notices.untaken(id).await.unwrap();
        let left = waiting.iter().map(Notice::text).collect::<Vec<_>>();
        assert_eq!(waiting.len(), 1);
        assert_eq!(left, ["And a used one?"]);
    }
}
