use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use shopper_actions::repositories::{CommitError, StoreError, TaskReportRepository};
use shopper_domain::buying::advice::Advice;
use shopper_domain::buying::criteria::CriteriaError;
use shopper_domain::choosing::pick::Pick;
use shopper_domain::task::TaskId;
use shopper_domain::task_report::{ReportBody, ReportNumber, TaskReport};
use sqlx::{SqliteConnection, SqlitePool};
use uuid::Uuid;

use crate::buying_documents::AdviceDocument;
use crate::choosing_documents::PickDocument;

pub struct TaskReportStore {
    pool: SqlitePool,
}

impl TaskReportStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn insert(
        connection: &mut SqliteConnection,
        report: &TaskReport,
    ) -> Result<(), CommitError> {
        let body = serde_json::to_string(&ReportBodyDocument::from(report.body()))
            .map_err(|error| StoreError::new("write a report", &error.to_string()))?;
        sqlx::query(
            "INSERT INTO reports (task, number, body) VALUES (?, ?, ?) \
             ON CONFLICT (task, number) DO NOTHING",
        )
        .bind(report.task().to_string())
        .bind(i64::from(report.number().value()))
        .bind(body)
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a report", &error.to_string()))?;
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ReportBodyDocument {
    Words(String),
    Advice(Box<AdviceDocument>),
    Pick(PickDocument),
}

impl From<&ReportBody> for ReportBodyDocument {
    fn from(body: &ReportBody) -> Self {
        match body {
            ReportBody::Words(text) => Self::Words(text.clone()),
            ReportBody::Advice(advice) => {
                Self::Advice(Box::new(AdviceDocument::from(advice.as_ref())))
            }
            ReportBody::Pick(pick) => Self::Pick(PickDocument::from(pick)),
        }
    }
}

impl TryFrom<ReportBodyDocument> for ReportBody {
    type Error = CriteriaError;

    fn try_from(document: ReportBodyDocument) -> Result<Self, CriteriaError> {
        match document {
            ReportBodyDocument::Words(text) => Ok(ReportBody::Words(text)),
            ReportBodyDocument::Advice(advice) => {
                Ok(ReportBody::Advice(Box::new(Advice::try_from(*advice)?)))
            }
            ReportBodyDocument::Pick(pick) => Ok(ReportBody::Pick(Pick::from(pick))),
        }
    }
}

#[derive(sqlx::FromRow)]
struct ReportRow {
    task: String,
    number: i64,
    body: String,
}

fn report(row: ReportRow) -> Result<TaskReport, StoreError> {
    let task = Uuid::parse_str(&row.task)
        .map(TaskId::new)
        .map_err(|error| StoreError::new("read a report", &error.to_string()))?;
    let body: ReportBodyDocument = serde_json::from_str(&row.body)
        .map_err(|error| StoreError::new("read a report", &error.to_string()))?;
    let number = u32::try_from(row.number)
        .map_err(|error| StoreError::new("read a report", &error.to_string()))?;
    let body = ReportBody::try_from(body)
        .map_err(|error| StoreError::new("read a report", &error.to_string()))?;

    Ok(TaskReport::new(task, ReportNumber::new(number), body))
}

#[async_trait]
impl TaskReportRepository for TaskReportStore {
    async fn by_task(&self, task: TaskId) -> Result<Vec<TaskReport>, StoreError> {
        let rows = sqlx::query_as::<_, ReportRow>(
            "SELECT task, number, body FROM reports WHERE task = ? ORDER BY number",
        )
        .bind(task.to_string())
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read a task's reports", &error.to_string()))?;
        rows.into_iter().map(report).collect()
    }

    async fn next_number(&self, task: TaskId) -> Result<ReportNumber, StoreError> {
        let number: Option<i64> =
            sqlx::query_scalar("SELECT MAX(number) FROM reports WHERE task = ?")
                .bind(task.to_string())
                .fetch_one(&self.pool)
                .await
                .map_err(|error| {
                    StoreError::new("read the next report number", &error.to_string())
                })?;
        Ok(ReportNumber::new(
            number.map_or(1, |value| value as u32 + 1),
        ))
    }
}
