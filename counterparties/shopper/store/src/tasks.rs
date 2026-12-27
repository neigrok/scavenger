use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use shopper_actions::repositories::{CommitError, StoreError, TaskRepository};
use shopper_domain::message::{MessageId, MessageNumber};
use shopper_domain::people::TelegramId;
use shopper_domain::task::{Plan, PlanMark, PlanStep, Task, TaskId, TaskState};
use shopper_domain::watch::WatchCadence;
use sqlx::{SqliteConnection, SqlitePool};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::documents::{milliseconds, read, time};

pub struct TaskStore {
    pool: SqlitePool,
}

impl TaskStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[derive(Serialize, Deserialize)]
struct PlanDocument {
    steps: Vec<StepDocument>,
}

#[derive(Serialize, Deserialize)]
struct StepDocument {
    text: String,
    mark: String,
}

impl From<&Plan> for PlanDocument {
    fn from(plan: &Plan) -> Self {
        Self {
            steps: plan
                .steps()
                .iter()
                .map(|step| StepDocument {
                    text: step.text().to_owned(),
                    mark: step.mark().name().to_owned(),
                })
                .collect(),
        }
    }
}

impl TryFrom<PlanDocument> for Plan {
    type Error = StoreError;

    fn try_from(document: PlanDocument) -> Result<Self, Self::Error> {
        let steps = document
            .steps
            .into_iter()
            .map(|step| {
                let mark = PlanMark::parse(&step.mark).ok_or_else(|| {
                    StoreError::new(
                        "read a plan",
                        &format!("its mark {:?} is none known", step.mark),
                    )
                })?;
                Ok(PlanStep::new(&step.text, mark))
            })
            .collect::<Result<Vec<_>, StoreError>>()?;
        Ok(Plan::new(steps))
    }
}

#[derive(sqlx::FromRow)]
struct TaskRow {
    id: String,
    person: i64,
    title: String,
    brief: String,
    state: String,
    plan: String,
    asked_bot: i64,
    asked_person: i64,
    asked_number: i64,
    tries: u32,
    report_by: Option<i64>,
    watch_until: Option<i64>,
    watch_cadence: Option<String>,
    watch_wakes_at: Option<i64>,
    watch_from: u32,
    market_told_at: Option<i64>,
    version: u32,
}

impl TaskRow {
    fn new(task: &Task) -> Result<Self, StoreError> {
        let asked = task.asked();
        let plan = serde_json::to_string(&PlanDocument::from(task.plan()))
            .map_err(|error| StoreError::new("write a task plan", &error.to_string()))?;
        Ok(Self {
            id: task.id().to_string(),
            person: task.person().value(),
            title: task.title().to_owned(),
            brief: task.brief().to_owned(),
            state: task.state().name().to_owned(),
            plan,
            asked_bot: asked.bot().value(),
            asked_person: asked.person().value(),
            asked_number: asked.number().value(),
            tries: task.tries(),
            report_by: task.report_by().map(milliseconds),
            watch_until: task.watch_until().map(milliseconds),
            watch_cadence: task.watch_cadence().map(|cadence| cadence.name().to_owned()),
            watch_wakes_at: task.watch_wakes_at().map(milliseconds),
            watch_from: task.watch_from(),
            market_told_at: task.market_told_at().map(milliseconds),
            version: task.version(),
        })
    }

    fn task(self) -> Result<Task, StoreError> {
        let unreadable = |reason: String| StoreError::new("read a task", &reason);
        let id = Uuid::parse_str(&self.id)
            .map(TaskId::new)
            .map_err(|error| unreadable(format!("its id doesn't read: {error}")))?;
        let state = TaskState::parse(&self.state)
            .ok_or_else(|| unreadable(format!("its state {:?} is none known", self.state)))?;
        let plan = Plan::try_from(read::<PlanDocument>(&self.plan)?)?;
        let watch_cadence = self
            .watch_cadence
            .map(|cadence| {
                WatchCadence::parse(&cadence).ok_or_else(|| {
                    unreadable(format!("its watch cadence {cadence:?} is none known"))
                })
            })
            .transpose()?;
        let asked = MessageId::new(
            TelegramId::new(self.asked_bot),
            TelegramId::new(self.asked_person),
            MessageNumber::new(self.asked_number),
        );
        Ok(Task::restored(
            id,
            TelegramId::new(self.person),
            &self.title,
            &self.brief,
            state,
            plan,
            asked,
            self.tries,
            self.report_by.map(time).transpose()?,
            self.watch_until.map(time).transpose()?,
            watch_cadence,
            self.watch_wakes_at.map(time).transpose()?,
            self.watch_from,
            self.market_told_at.map(time).transpose()?,
            self.version,
        ))
    }
}

impl TaskStore {
    pub async fn insert(connection: &mut SqliteConnection, task: &Task) -> Result<(), CommitError> {
        let row = TaskRow::new(task)?;
        sqlx::query(
            "INSERT INTO tasks (id, person, title, brief, state, plan, asked_bot, asked_person, \
             asked_number, tries, report_by, watch_until, watch_cadence, watch_wakes_at, watch_from, \
             market_told_at, version) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT (id) DO NOTHING",
        )
        .bind(row.id)
        .bind(row.person)
        .bind(row.title)
        .bind(row.brief)
        .bind(row.state)
        .bind(row.plan)
        .bind(row.asked_bot)
        .bind(row.asked_person)
        .bind(row.asked_number)
        .bind(row.tries)
        .bind(row.report_by)
        .bind(row.watch_until)
        .bind(row.watch_cadence)
        .bind(row.watch_wakes_at)
        .bind(row.watch_from)
        .bind(row.market_told_at)
        .bind(row.version)
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a task", &error.to_string()))?;
        Ok(())
    }

    pub async fn replace(
        connection: &mut SqliteConnection,
        task: &Task,
    ) -> Result<(), CommitError> {
        let row = TaskRow::new(task)?;
        let updated = sqlx::query(
            "UPDATE tasks SET title = ?, brief = ?, state = ?, plan = ?, tries = ?, report_by = ?, watch_until = ?, \
             watch_cadence = ?, watch_wakes_at = ?, watch_from = ?, market_told_at = ?, version = ? WHERE id = ? AND version = ?",
        )
        .bind(row.title)
        .bind(row.brief)
        .bind(row.state)
        .bind(row.plan)
        .bind(row.tries)
        .bind(row.report_by)
        .bind(row.watch_until)
        .bind(row.watch_cadence)
        .bind(row.watch_wakes_at)
        .bind(row.watch_from)
        .bind(row.market_told_at)
        .bind(row.version)
        .bind(&row.id)
        .bind(i64::from(task.version() - 1))
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a changed task", &error.to_string()))?;
        match updated.rows_affected() {
            0 => Err(CommitError::OutdatedTask(task.id())),
            _ => Ok(()),
        }
    }
}

#[async_trait]
impl TaskRepository for TaskStore {
    async fn find(&self, id: TaskId) -> Result<Option<Task>, StoreError> {
        let row = sqlx::query_as::<_, TaskRow>("SELECT * FROM tasks WHERE id = ?")
            .bind(id.to_string())
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| StoreError::new("find a task", &error.to_string()))?;
        row.map(TaskRow::task).transpose()
    }

    async fn open(&self, person: TelegramId) -> Result<Vec<Task>, StoreError> {
        let rows = sqlx::query_as::<_, TaskRow>(
            "SELECT * FROM tasks WHERE person = ? AND state IN ('working', 'waiting', 'watching') ORDER BY id",
        )
        .bind(person.value())
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read a person's open tasks", &error.to_string()))?;
        rows.into_iter().map(TaskRow::task).collect()
    }

    async fn of_person(
        &self,
        person: TelegramId,
        include_ended: bool,
    ) -> Result<Vec<Task>, StoreError> {
        let rows = if include_ended {
            sqlx::query_as::<_, TaskRow>("SELECT * FROM tasks WHERE person = ? ORDER BY id")
                .bind(person.value())
                .fetch_all(&self.pool)
                .await
        } else {
            sqlx::query_as::<_, TaskRow>(
                "SELECT * FROM tasks WHERE person = ? AND state IN ('working', 'waiting', 'watching') ORDER BY id",
            )
            .bind(person.value())
            .fetch_all(&self.pool)
            .await
        }
        .map_err(|error| StoreError::new("read a person's tasks", &error.to_string()))?;
        rows.into_iter().map(TaskRow::task).collect()
    }

    async fn due(&self) -> Result<Vec<Task>, StoreError> {
        let rows = sqlx::query_as::<_, TaskRow>(
            "SELECT * FROM tasks WHERE state NOT IN ('stopped', 'failed') AND ( \
                 EXISTS (SELECT 1 FROM notices WHERE session = 'task:' || tasks.id AND turn IS NULL AND wakes = 1 \
                     AND (kind != 'progress' OR tasks.state != 'reported')) \
                 OR EXISTS (SELECT 1 FROM sessions WHERE id = 'task:' || tasks.id AND state = 'working') \
             ) ORDER BY id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read the due tasks", &error.to_string()))?;
        rows.into_iter().map(TaskRow::task).collect()
    }

    async fn open_all(&self) -> Result<Vec<Task>, StoreError> {
        let rows = sqlx::query_as::<_, TaskRow>(
            "SELECT * FROM tasks WHERE state IN ('working', 'waiting', 'watching') ORDER BY id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read the open tasks", &error.to_string()))?;
        rows.into_iter().map(TaskRow::task).collect()
    }

    async fn waking_watch(&self, now: OffsetDateTime) -> Result<Vec<Task>, StoreError> {
        let rows = sqlx::query_as::<_, TaskRow>(
            "SELECT * FROM tasks WHERE state = 'watching' AND watch_wakes_at IS NOT NULL AND watch_wakes_at <= ?",
        )
        .bind(milliseconds(now))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| StoreError::new("read waking watches", &e.to_string()))?;
        rows.into_iter().map(TaskRow::task).collect()
    }

    async fn ended_watch(&self, now: OffsetDateTime) -> Result<Vec<Task>, StoreError> {
        let rows = sqlx::query_as::<_, TaskRow>(
            "SELECT * FROM tasks WHERE state IN ('working', 'waiting', 'watching') AND watch_until IS NOT NULL AND watch_until <= ?",
        )
        .bind(milliseconds(now))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| StoreError::new("read ended watches", &e.to_string()))?;
        rows.into_iter().map(TaskRow::task).collect()
    }

    async fn open_count(&self, person: TelegramId) -> Result<usize, StoreError> {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM tasks WHERE person = ? AND state IN ('working', 'waiting', 'watching')",
        )
        .bind(person.value())
        .fetch_one(&self.pool)
        .await
        .map_err(|error| StoreError::new("count a person's open tasks", &error.to_string()))?;
        Ok(count as usize)
    }
}
