use async_trait::async_trait;
use shopper_actions::repositories::{CommitError, KindRepository, StoreError};
use shopper_domain::buying::condition::Condition;
use shopper_domain::buying::kind::{Kind, KindFact, KindName};
use shopper_domain::buying::value::Variable;
use sqlx::{SqliteConnection, SqlitePool};

use crate::buying_documents::{ConditionDocument, KindFactDocument};
use crate::documents::{read, written};

pub struct KindStore {
    pool: SqlitePool,
}

#[derive(sqlx::FromRow)]
struct KindRow {
    key: String,
    name: String,
    covers: String,
    facts: String,
    unfound: String,
    version: u32,
}

impl KindRow {
    fn new(kind: &Kind) -> Result<Self, StoreError> {
        let covers = kind.covers().iter().map(ConditionDocument::from).collect::<Vec<_>>();
        let facts = kind.facts().iter().map(KindFactDocument::from).collect::<Vec<_>>();
        let unfound = kind.unfound().iter().map(ToString::to_string).collect::<Vec<_>>();

        Ok(Self {
            key: kind.name().key(),
            name: kind.name().as_str().to_owned(),
            covers: written(&covers)?,
            facts: written(&facts)?,
            unfound: written(&unfound)?,
            version: kind.version(),
        })
    }

    fn kind(self) -> Result<Kind, StoreError> {
        let covers = read::<Vec<ConditionDocument>>(&self.covers)?;
        let facts = read::<Vec<KindFactDocument>>(&self.facts)?;
        let unfound = read::<Vec<String>>(&self.unfound)?;

        Ok(Kind::restored(
            KindName::new(&self.name),
            covers.into_iter().map(Condition::from).collect(),
            facts.into_iter().map(KindFact::from).collect(),
            unfound.iter().map(|name| Variable::new(name)).collect(),
            self.version,
        ))
    }
}

impl KindStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    // another purchase may have looked it up meanwhile: then what it learnt is learnt upon
    pub async fn insert(connection: &mut SqliteConnection, kind: &Kind) -> Result<(), CommitError> {
        let row = KindRow::new(kind)?;
        let inserted = sqlx::query(
            "INSERT INTO kinds (key, name, covers, facts, unfound, version) VALUES (?, ?, ?, ?, ?, ?) \
             ON CONFLICT (key) DO NOTHING",
        )
        .bind(row.key)
        .bind(row.name)
        .bind(row.covers)
        .bind(row.facts)
        .bind(row.unfound)
        .bind(row.version)
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a kind", &error.to_string()))?;

        match inserted.rows_affected() {
            0 => Err(CommitError::OutdatedKind(kind.name().clone())),
            _ => Ok(()),
        }
    }

    pub async fn replace(
        connection: &mut SqliteConnection,
        kind: &Kind,
    ) -> Result<(), CommitError> {
        let row = KindRow::new(kind)?;
        let updated = sqlx::query(
            "UPDATE kinds SET name = ?, covers = ?, facts = ?, unfound = ?, version = ? WHERE key = ? AND version = ?",
        )
        .bind(row.name)
        .bind(row.covers)
        .bind(row.facts)
        .bind(row.unfound)
        .bind(row.version)
        .bind(row.key)
        .bind(row.version - 1)
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a changed kind", &error.to_string()))?;

        match updated.rows_affected() {
            0 => Err(CommitError::OutdatedKind(kind.name().clone())),
            _ => Ok(()),
        }
    }
}

#[async_trait]
impl KindRepository for KindStore {
    async fn find(&self, name: &KindName) -> Result<Option<Kind>, StoreError> {
        let row = sqlx::query_as::<_, KindRow>("SELECT * FROM kinds WHERE key = ?")
            .bind(name.key())
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| StoreError::new("find a kind", &error.to_string()))?;

        row.map(KindRow::kind).transpose()
    }

    async fn all(&self) -> Result<Vec<Kind>, StoreError> {
        let rows = sqlx::query_as::<_, KindRow>("SELECT * FROM kinds ORDER BY key")
            .fetch_all(&self.pool)
            .await
            .map_err(|error| StoreError::new("read the kinds", &error.to_string()))?;

        rows.into_iter().map(KindRow::kind).collect()
    }
}
