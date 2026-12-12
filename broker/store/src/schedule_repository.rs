use async_trait::async_trait;
use broker_actions::repositories::{Page, ScheduleFilter, ScheduleRepository};
use broker_actions::store::StoreError;
use broker_domain::client::ClientId;
use broker_domain::cron::Cron;
use broker_domain::order::{Content, OrderId};
use broker_domain::schedule::{NextFire, Schedule, ScheduleId, ScheduleState, ScheduleTerms};
use sqlx::types::Uuid;
use time::{Duration, OffsetDateTime};

use crate::pg_transaction::PgTransaction;

pub struct PgScheduleRepository {
    transaction: PgTransaction,
}

#[derive(sqlx::FromRow)]
struct ScheduleRow {
    id: Uuid,
    seeker: String,
    template: String,
    template_canonical: String,
    cron: String,
    active_for: i64,
    state: String,
    next_fire_at: Option<OffsetDateTime>,
    current_order: Option<Uuid>,
    last_error: Option<String>,
}

impl TryFrom<ScheduleRow> for Schedule {
    type Error = StoreError;

    fn try_from(row: ScheduleRow) -> Result<Self, StoreError> {
        let Ok(cron) = Cron::parse(&row.cron) else {
            return Err(StoreError::Unreadable {
                kind: "cron",
                value: row.cron,
            });
        };

        let next_fire = match (ScheduleState::from_name(&row.state), row.next_fire_at) {
            (Some(ScheduleState::Running), Some(at)) => NextFire::At(at),
            (Some(ScheduleState::Paused), None) => NextFire::Paused,
            (Some(ScheduleState::Ended), None) => NextFire::Never,
            (Some(ScheduleState::Running), None)
            | (Some(ScheduleState::Paused | ScheduleState::Ended), Some(_))
            | (None, _) => {
                return Err(StoreError::Unreadable {
                    kind: "schedule state and next fire time",
                    value: format!("{} {:?}", row.state, row.next_fire_at),
                });
            }
        };

        let terms = ScheduleTerms::new(
            Content::new(row.template, row.template_canonical),
            cron,
            Duration::seconds(row.active_for),
        );

        Ok(Schedule::new(
            ScheduleId::new(row.id),
            ClientId::new(row.seeker),
            terms,
            next_fire,
            row.current_order.map(OrderId::new),
            row.last_error,
        ))
    }
}

impl PgScheduleRepository {
    pub fn new(transaction: PgTransaction) -> Self {
        Self { transaction }
    }

    pub async fn insert(&self, schedule: &Schedule) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let terms = schedule.terms();
        sqlx::query(
            "INSERT INTO schedules (id, seeker, template, template_canonical, cron, active_for, state, \
             next_fire_at, current_order, last_error) \
             VALUES ($1, $2, $3::json, $4, $5, $6, $7, $8, $9, $10)",
        )
        .bind(schedule.id().value())
        .bind(schedule.seeker().as_str())
        .bind(terms.template().text())
        .bind(terms.template().canonical())
        .bind(terms.cron().text())
        .bind(terms.active_for().whole_seconds())
        .bind(schedule.state().name())
        .bind(schedule.next_fire().at())
        .bind(schedule.current_order().map(OrderId::value))
        .bind(schedule.last_error())
        .execute(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
    }

    pub async fn update(&self, schedule: &Schedule) -> Result<(), StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let terms = schedule.terms();
        sqlx::query(
            "UPDATE schedules SET template = $2::json, template_canonical = $3, cron = $4, \
             active_for = $5, state = $6, next_fire_at = $7, current_order = $8, last_error = $9 \
             WHERE id = $1",
        )
        .bind(schedule.id().value())
        .bind(terms.template().text())
        .bind(terms.template().canonical())
        .bind(terms.cron().text())
        .bind(terms.active_for().whole_seconds())
        .bind(schedule.state().name())
        .bind(schedule.next_fire().at())
        .bind(schedule.current_order().map(OrderId::value))
        .bind(schedule.last_error())
        .execute(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        Ok(())
    }
}

#[async_trait]
impl ScheduleRepository for PgScheduleRepository {
    async fn find(&self, id: ScheduleId) -> Result<Option<Schedule>, StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let row: Option<ScheduleRow> = sqlx::query_as(
            "SELECT id, seeker, template::text AS template, template_canonical, cron, active_for, \
             state, next_fire_at, current_order, last_error FROM schedules WHERE id = $1",
        )
        .bind(id.value())
        .fetch_optional(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        row.map(Schedule::try_from).transpose()
    }

    async fn list(&self, filter: &ScheduleFilter, page: Page) -> Result<Vec<Schedule>, StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let rows: Vec<ScheduleRow> = sqlx::query_as(
            "SELECT id, seeker, template::text AS template, template_canonical, cron, active_for, \
             state, next_fire_at, current_order, last_error FROM schedules \
             WHERE ($1::text IS NULL OR seeker = $1) AND ($2::text IS NULL OR state = $2) \
             ORDER BY position OFFSET $3 LIMIT $4",
        )
        .bind(filter.seeker.as_ref().map(ClientId::as_str))
        .bind(filter.state.map(ScheduleState::name))
        .bind(page.offset() as i64)
        .bind(page.limit() as i64)
        .fetch_all(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        rows.into_iter().map(Schedule::try_from).collect()
    }

    async fn list_due(&self, now: OffsetDateTime) -> Result<Vec<Schedule>, StoreError> {
        let mut transaction = self.transaction.lock().await?;

        let rows: Vec<ScheduleRow> = sqlx::query_as(
            "SELECT id, seeker, template::text AS template, template_canonical, cron, active_for, \
             state, next_fire_at, current_order, last_error FROM schedules \
             WHERE state = 'running' AND next_fire_at <= $1 ORDER BY next_fire_at, position",
        )
        .bind(now)
        .fetch_all(&mut **transaction)
        .await
        .map_err(|error| StoreError::Database(error.into()))?;

        rows.into_iter().map(Schedule::try_from).collect()
    }
}
