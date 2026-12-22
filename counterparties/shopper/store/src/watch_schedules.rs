use async_trait::async_trait;
use shopper_actions::repositories::{CommitError, StoreError, WatchScheduleRepository};
use shopper_domain::search::OrderId;
use shopper_domain::task::TaskId;
use shopper_domain::watch::{WatchCadence, WatchId, WatchSchedule, WatchState};
use sqlx::{SqliteConnection, SqlitePool};
use uuid::Uuid;

pub struct WatchScheduleStore {
    pool: SqlitePool,
}

impl WatchScheduleStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[derive(sqlx::FromRow)]
struct WatchRow {
    id: String,
    task: String,
    name: String,
    terms: String,
    cadence: String,
    state: String,
    current_order: Option<String>,
    last_error: Option<String>,
    version: u32,
}

impl WatchRow {
    fn new(watch: &WatchSchedule) -> Self {
        Self {
            id: watch.id().uuid().to_string(),
            task: watch.task().to_string(),
            name: watch.name().to_owned(),
            terms: watch.terms().to_owned(),
            cadence: watch.cadence().name().to_owned(),
            state: watch.state().name().to_owned(),
            current_order: watch.current_order().map(|order| order.uuid().to_string()),
            last_error: watch.last_error().map(str::to_owned),
            version: watch.version(),
        }
    }

    fn watch(self) -> Result<WatchSchedule, StoreError> {
        let unreadable = |reason: String| StoreError::new("read a watch", &reason);
        let id = Uuid::parse_str(&self.id)
            .map(WatchId::new)
            .map_err(|error| unreadable(format!("its id doesn't read: {error}")))?;
        let task = Uuid::parse_str(&self.task)
            .map(TaskId::new)
            .map_err(|error| unreadable(format!("its task doesn't read: {error}")))?;
        let cadence = WatchCadence::parse(&self.cadence)
            .ok_or_else(|| unreadable(format!("its cadence {:?} is none known", self.cadence)))?;
        let state = WatchState::parse(&self.state)
            .ok_or_else(|| unreadable(format!("its state {:?} is none known", self.state)))?;
        let current_order = self
            .current_order
            .map(|order| {
                Uuid::parse_str(&order)
                    .map(OrderId::new)
                    .map_err(|error| unreadable(format!("its order doesn't read: {error}")))
            })
            .transpose()?;
        Ok(WatchSchedule::restored(
            id,
            task,
            &self.name,
            &self.terms,
            cadence,
            state,
            current_order,
            self.last_error,
            self.version,
        ))
    }
}

impl WatchScheduleStore {
    pub async fn insert(
        connection: &mut SqliteConnection,
        watch: &WatchSchedule,
    ) -> Result<(), CommitError> {
        let row = WatchRow::new(watch);
        sqlx::query(
            "INSERT INTO watch_schedules (id, task, name, terms, cadence, state, current_order, last_error, version) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT (id) DO NOTHING",
        )
        .bind(row.id)
        .bind(row.task)
        .bind(row.name)
        .bind(row.terms)
        .bind(row.cadence)
        .bind(row.state)
        .bind(row.current_order)
        .bind(row.last_error)
        .bind(row.version)
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a watch", &error.to_string()))?;
        Ok(())
    }

    pub async fn replace(
        connection: &mut SqliteConnection,
        watch: &WatchSchedule,
    ) -> Result<(), CommitError> {
        let row = WatchRow::new(watch);
        let updated = sqlx::query(
            "UPDATE watch_schedules SET cadence = ?, state = ?, current_order = ?, last_error = ?, version = ? \
             WHERE id = ? AND version = ?",
        )
        .bind(row.cadence)
        .bind(row.state)
        .bind(row.current_order)
        .bind(row.last_error)
        .bind(row.version)
        .bind(&row.id)
        .bind(i64::from(watch.version() - 1))
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a changed watch", &error.to_string()))?;
        match updated.rows_affected() {
            0 => Err(CommitError::OutdatedWatch(watch.id())),
            _ => Ok(()),
        }
    }
}

#[async_trait]
impl WatchScheduleRepository for WatchScheduleStore {
    async fn find(&self, id: WatchId) -> Result<Option<WatchSchedule>, StoreError> {
        let row = sqlx::query_as::<_, WatchRow>("SELECT * FROM watch_schedules WHERE id = ?")
            .bind(id.uuid().to_string())
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| StoreError::new("find a watch", &error.to_string()))?;
        row.map(WatchRow::watch).transpose()
    }

    async fn by_task(&self, task: TaskId) -> Result<Vec<WatchSchedule>, StoreError> {
        let rows = sqlx::query_as::<_, WatchRow>(
            "SELECT * FROM watch_schedules WHERE task = ? ORDER BY id",
        )
        .bind(task.to_string())
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read a task's watches", &error.to_string()))?;
        rows.into_iter().map(WatchRow::watch).collect()
    }

    async fn unsettled(&self) -> Result<Vec<WatchSchedule>, StoreError> {
        let rows = sqlx::query_as::<_, WatchRow>(
            "SELECT * FROM watch_schedules WHERE state IN ('pending', 'ending') ORDER BY id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read unsettled watches", &error.to_string()))?;
        rows.into_iter().map(WatchRow::watch).collect()
    }

    async fn running(&self) -> Result<Vec<WatchSchedule>, StoreError> {
        let rows = sqlx::query_as::<_, WatchRow>(
            "SELECT * FROM watch_schedules WHERE state = 'running' ORDER BY id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read running watches", &error.to_string()))?;
        rows.into_iter().map(WatchRow::watch).collect()
    }
}

#[cfg(test)]
mod tests {
    use shopper_actions::repositories::{Batches, TaskRepository, WatchScheduleRepository};
    use shopper_domain::batch::{Batch, Write};
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::people::TelegramId;
    use shopper_domain::task::{Task, TaskId};
    use time::macros::datetime;

    use super::*;
    use crate::Database;

    #[tokio::test]
    async fn a_watching_task_and_its_schedule_are_kept_and_read_back() {
        let folder = tempfile::tempdir().unwrap();
        let database = Database::open(&folder.path().join("shopper.db")).await.unwrap();
        let batches = database.batches();
        let tasks = database.tasks();
        let watches = database.watch_schedules();
        let person = TelegramId::new(100);
        let asked = MessageId::new(TelegramId::new(1), person, MessageNumber::new(4));
        let now = datetime!(2026-12-22 10:00 UTC);
        let task = Task::new(
            TaskId::new(Uuid::from_u128(1)),
            person,
            "A display",
            "27 inch OLED",
            asked,
        )
        .reported(false, 0)
        .unwrap()
        .watched(WatchCadence::Every6Hours, now + time::Duration::days(30), 2)
        .unwrap();
        let watch = WatchSchedule::new(
            WatchId::new(Uuid::from_u128(2)),
            task.id(),
            "Dell display",
            r#"{"want":"Dell display"}"#,
            WatchCadence::Every6Hours,
        )
        .running(
            Some(OrderId::new(Uuid::from_u128(3))),
            Some("the broker is away".to_owned()),
        );
        let mut batch = Batch::new();
        batch.write(Write::NewTask(task.clone()));
        batch.write(Write::NewWatch(watch.clone()));
        batches.commit(&batch).await.unwrap();

        let kept_task = tasks.find(task.id()).await.unwrap().unwrap();
        let kept_watch = watches.find(watch.id()).await.unwrap().unwrap();

        assert_eq!(kept_task.state(), shopper_domain::task::TaskState::Watching);
        assert_eq!(kept_task.watch_cadence(), Some(WatchCadence::Every6Hours));
        assert_eq!(
            kept_task.watch_until(),
            Some(now + time::Duration::days(30))
        );
        assert_eq!(kept_watch, watch);
    }
}
