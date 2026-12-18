use async_trait::async_trait;
use shopper_actions::repositories::{CommitError, StepRepository, StoreError};
use shopper_domain::errand::ErrandId;
use shopper_domain::people::TelegramId;
use shopper_domain::search::OrderId;
use shopper_domain::step::{Step, StepId, StepState, Work};
use sqlx::{SqliteConnection, SqlitePool};
use uuid::Uuid;

use crate::documents::{milliseconds, time};

pub struct StepStore {
    pool: SqlitePool,
}

#[derive(sqlx::FromRow)]
struct StepRow {
    id: String,
    errand: String,
    person: i64,
    work: String,
    order_id: Option<String>,
    revision: Option<u32>,
    round: u32,
    state: String,
    tries: u32,
    due_at: i64,
    trouble: Option<String>,
    version: u32,
}

impl From<&Step> for StepRow {
    fn from(step: &Step) -> Self {
        let (order, revision, round) = match step.work() {
            Work::Ask(order) | Work::Cancel(order) => (Some(order), None, 0),
            Work::Research { revision, round }
            | Work::Sift { revision, round }
            | Work::Compare { revision, round }
            | Work::Answer { revision, round } => (None, Some(revision), round),
        };
        let state = match step.state() {
            StepState::Due => "due",
            StepState::Underway => "underway",
            StepState::Done => "done",
            StepState::Failed => "failed",
        };

        Self {
            id: step.id().uuid().to_string(),
            errand: step.errand().to_string(),
            person: step.person().value(),
            work: step.work().name().to_owned(),
            order_id: order.map(|order| order.uuid().to_string()),
            revision,
            round,
            state: state.to_owned(),
            tries: step.tries(),
            due_at: milliseconds(step.due_at()),
            trouble: step.trouble().map(str::to_owned),
            version: step.version(),
        }
    }
}

impl TryFrom<StepRow> for Step {
    type Error = StoreError;

    fn try_from(row: StepRow) -> Result<Self, StoreError> {
        let unreadable =
            |reason: String| StoreError::new("read a step", &format!("step {} {reason}", row.id));

        let id = |text: &str| {
            Uuid::parse_str(text)
                .map_err(|error| unreadable(format!("names \"{text}\", which is no uuid: {error}")))
        };
        let order = row.order_id.as_deref().map(id).transpose()?.map(OrderId::new);
        let work = match (row.work.as_str(), order, row.revision) {
            ("ask", Some(order), None) => Work::Ask(order),
            ("cancel", Some(order), None) => Work::Cancel(order),
            ("research", None, Some(revision)) => Work::Research {
                revision,
                round: row.round,
            },
            ("sift", None, Some(revision)) => Work::Sift {
                revision,
                round: row.round,
            },
            ("compare", None, Some(revision)) => Work::Compare {
                revision,
                round: row.round,
            },
            ("answer", None, Some(revision)) => Work::Answer {
                revision,
                round: row.round,
            },
            (other, _, _) => return Err(unreadable(format!("has work called \"{other}\""))),
        };
        let state = match row.state.as_str() {
            "due" => StepState::Due,
            "underway" => StepState::Underway,
            "done" => StepState::Done,
            "failed" => StepState::Failed,
            other => return Err(unreadable(format!("has a state called \"{other}\""))),
        };

        let step = Step::new(
            ErrandId::new(id(&row.errand)?),
            TelegramId::new(row.person),
            work,
            time(row.due_at)?,
        );

        Ok(step.restored(state, row.tries, row.trouble, row.version))
    }
}

impl StepStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    // a need worked out again is the step it was
    pub async fn insert(connection: &mut SqliteConnection, step: &Step) -> Result<(), CommitError> {
        let row = StepRow::from(step);

        sqlx::query(
            "INSERT INTO steps \
             (id, errand, person, work, order_id, revision, round, state, tries, due_at, trouble, version) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT (id) DO NOTHING",
        )
        .bind(row.id)
        .bind(row.errand)
        .bind(row.person)
        .bind(row.work)
        .bind(row.order_id)
        .bind(row.revision)
        .bind(row.round)
        .bind(row.state)
        .bind(row.tries)
        .bind(row.due_at)
        .bind(row.trouble)
        .bind(row.version)
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a new step", &error.to_string()))?;

        Ok(())
    }

    pub async fn replace(
        connection: &mut SqliteConnection,
        step: &Step,
    ) -> Result<(), CommitError> {
        let row = StepRow::from(step);

        let replaced = sqlx::query(
            "UPDATE steps SET state = ?, tries = ?, due_at = ?, trouble = ?, version = ? \
             WHERE id = ? AND version = ?",
        )
        .bind(row.state)
        .bind(row.tries)
        .bind(row.due_at)
        .bind(row.trouble)
        .bind(row.version)
        .bind(row.id)
        .bind(row.version - 1)
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a changed step", &error.to_string()))?;

        match replaced.rows_affected() {
            0 => Err(CommitError::OutdatedStep(step.id())),
            _ => Ok(()),
        }
    }

    pub async fn delete(connection: &mut SqliteConnection, step: &Step) -> Result<(), CommitError> {
        let deleted = sqlx::query("DELETE FROM steps WHERE id = ? AND version = ?")
            .bind(step.id().uuid().to_string())
            .bind(step.version())
            .execute(connection)
            .await
            .map_err(|error| StoreError::new("drop a step", &error.to_string()))?;

        match deleted.rows_affected() {
            0 => Err(CommitError::OutdatedStep(step.id())),
            _ => Ok(()),
        }
    }
}

#[async_trait]
impl StepRepository for StepStore {
    async fn find(&self, id: StepId) -> Result<Option<Step>, StoreError> {
        let row = sqlx::query_as::<_, StepRow>("SELECT * FROM steps WHERE id = ?")
            .bind(id.uuid().to_string())
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| StoreError::new("find a step", &error.to_string()))?;

        row.map(Step::try_from).transpose()
    }

    async fn open(&self) -> Result<Vec<Step>, StoreError> {
        let rows = sqlx::query_as::<_, StepRow>(
            "SELECT * FROM steps WHERE state IN ('due', 'underway') ORDER BY number",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read the open steps", &error.to_string()))?;

        rows.into_iter().map(Step::try_from).collect()
    }
}
