use counterparty::placing::ids::OrderId;
use serde::{Deserialize, Serialize};
use sqlx::sqlite::SqliteRow;
use sqlx::{Row, SqliteConnection, SqlitePool};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::numbers::OrderNumber;
use crate::domain::order::{Look, Order, OrderState, Source};
use crate::store::batches::CommitError;
use crate::store::database::StoreError;

pub struct OrderStore {
    pool: SqlitePool,
}

#[derive(Deserialize, Serialize)]
struct SourceDocument {
    name: String,
    look: LookDocument,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum LookDocument {
    Asked,
    NotForThis {
        reason: Option<String>,
    },
    Looking,
    Looked {
        #[serde(with = "time::serde::rfc3339")]
        at: OffsetDateTime,
    },
    Missed {
        what: String,
        #[serde(with = "time::serde::rfc3339")]
        at: OffsetDateTime,
    },
}

impl From<&Look> for LookDocument {
    fn from(look: &Look) -> Self {
        match look.clone() {
            Look::Asked => LookDocument::Asked,
            Look::NotForThis { reason } => LookDocument::NotForThis { reason },
            Look::Looking => LookDocument::Looking,
            Look::Looked { at } => LookDocument::Looked { at },
            Look::Missed { what, at } => LookDocument::Missed { what, at },
        }
    }
}

impl From<LookDocument> for Look {
    fn from(look: LookDocument) -> Self {
        match look {
            LookDocument::Asked => Look::Asked,
            LookDocument::NotForThis { reason } => Look::NotForThis { reason },
            LookDocument::Looking => Look::Looking,
            LookDocument::Looked { at } => Look::Looked { at },
            LookDocument::Missed { what, at } => Look::Missed { what, at },
        }
    }
}

impl OrderStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn all(&self) -> Result<Vec<Order>, StoreError> {
        let rows =
            sqlx::query("SELECT * FROM orders ORDER BY number").fetch_all(&self.pool).await?;

        rows.iter().map(Self::order).collect()
    }

    pub async fn find(&self, number: OrderNumber) -> Result<Option<Order>, StoreError> {
        let row = sqlx::query("SELECT * FROM orders WHERE number = ?")
            .bind(number.value())
            .fetch_optional(&self.pool)
            .await?;

        row.as_ref().map(Self::order).transpose()
    }

    pub async fn next_number(&self) -> Result<OrderNumber, StoreError> {
        let next = sqlx::query_scalar("SELECT coalesce(max(number), 0) + 1 FROM orders")
            .fetch_one(&self.pool)
            .await?;

        Ok(OrderNumber::new(next))
    }

    pub async fn insert(
        connection: &mut SqliteConnection,
        order: &Order,
    ) -> Result<(), CommitError> {
        sqlx::query(
            "INSERT INTO orders (number, id, content, placed_at, active_until, state, sources, findings_read, \
             findings_posted, checked_at, version) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1)",
        )
        .bind(order.number().value())
        .bind(order.id().uuid().to_string())
        .bind(order.content())
        .bind(order.placed_at())
        .bind(order.active_until())
        .bind(order.state().name())
        .bind(Self::sources(order)?)
        .bind(order.findings_read() as i64)
        .bind(order.findings_posted() as i64)
        .bind(order.checked_at())
        .execute(connection)
        .await?;

        Ok(())
    }

    pub async fn update(
        connection: &mut SqliteConnection,
        order: &Order,
    ) -> Result<(), CommitError> {
        let updated = sqlx::query(
            "UPDATE orders SET state = ?, sources = ?, findings_read = ?, findings_posted = ?, checked_at = ?, \
             version = version + 1 WHERE number = ? AND version = ?",
        )
        .bind(order.state().name())
        .bind(Self::sources(order)?)
        .bind(order.findings_read() as i64)
        .bind(order.findings_posted() as i64)
        .bind(order.checked_at())
        .bind(order.number().value())
        .bind(order.version())
        .execute(connection)
        .await?;

        CommitError::refuse_outdated(&updated)
    }

    fn sources(order: &Order) -> Result<String, StoreError> {
        let sources = order.sources().iter().map(|source| SourceDocument {
            name: source.name().to_owned(),
            look: LookDocument::from(source.look()),
        });

        serde_json::to_string(&sources.collect::<Vec<_>>())
            .map_err(|error| StoreError::Unreadable(error.to_string()))
    }

    fn order(row: &SqliteRow) -> Result<Order, StoreError> {
        let unreadable = |reason: String| StoreError::Unreadable(reason);
        let id = row.try_get::<String, _>("id")?;
        let id = Uuid::parse_str(&id).map_err(|error| unreadable(error.to_string()))?;
        let state = row.try_get::<String, _>("state")?;
        let state = OrderState::parsed(&state)
            .ok_or_else(|| unreadable(format!("an order in the state {state}")))?;
        let sources = row.try_get::<String, _>("sources")?;
        let sources = serde_json::from_str::<Vec<SourceDocument>>(&sources)
            .map_err(|error| unreadable(error.to_string()))?;

        let order = Order::new(
            OrderNumber::new(row.try_get("number")?),
            OrderId::new(id),
            row.try_get("content")?,
            row.try_get("placed_at")?,
            row.try_get("active_until")?,
        );

        Ok(order.stored(
            state,
            sources
                .into_iter()
                .map(|source| Source::stored(source.name, Look::from(source.look)))
                .collect(),
            row.try_get::<i64, _>("findings_read")? as u64,
            row.try_get::<i64, _>("findings_posted")? as u64,
            row.try_get("checked_at")?,
            row.try_get("version")?,
        ))
    }
}
