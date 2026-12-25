use std::path::Path;
use std::time::Duration;

use log::LevelFilter;
use serde_json::Value;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{ConnectOptions, SqlitePool};
use tokio::sync::watch;

use crate::error::Error;
use crate::shoppers::{Shopper, Shoppers};
use crate::update::{MessageKey, Update};

// what the shoppers are still to take, and whose part of a chat each message is
pub struct Store {
    pool: SqlitePool,
    newest: watch::Sender<i64>,
}

impl Store {
    pub async fn open(path: &Path) -> Result<Self, Error> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .busy_timeout(Duration::from_secs(10))
            .log_statements(LevelFilter::Debug);
        // one connection, so that a write never finds what it has read changed by another
        let pool = SqlitePoolOptions::new().max_connections(1).connect_with(options).await?;
        sqlx::migrate!().run(&pool).await?;

        Ok(Self {
            pool,
            newest: watch::Sender::new(0),
        })
    }

    pub async fn taken(&self) -> Result<Option<i64>, Error> {
        Ok(sqlx::query_scalar("SELECT taken FROM cursor").fetch_optional(&self.pool).await?)
    }

    // hands an update to the shopper whose message it is about, or to all, and only then counts it as taken: a
    // message sent to one shopper stays with it, so a reply to that goes there too
    pub async fn hand_out(&self, update: &Update, shoppers: &Shoppers) -> Result<(), Error> {
        let mut transaction = self.pool.begin().await?;

        let owner = match update.about() {
            Some(about) => {
                sqlx::query_scalar::<_, String>(
                    "SELECT shopper FROM messages WHERE chat = ? AND number = ?",
                )
                .bind(about.chat())
                .bind(about.number())
                .fetch_optional(&mut *transaction)
                .await?
            }
            None => None,
        };
        let addressed = shoppers.addressed(owner.as_deref());
        for shopper in &addressed {
            sqlx::query("INSERT OR IGNORE INTO updates (shopper, id, body) VALUES (?, ?, ?)")
                .bind(shopper.name())
                .bind(update.id())
                .bind(update.body().to_string())
                .execute(&mut *transaction)
                .await?;
        }

        if let ([only], Some(_), Some(written)) = (addressed.as_slice(), &owner, update.written()) {
            sqlx::query("INSERT OR REPLACE INTO messages (chat, number, shopper) VALUES (?, ?, ?)")
                .bind(written.chat())
                .bind(written.number())
                .bind(only.name())
                .execute(&mut *transaction)
                .await?;
        }

        sqlx::query("INSERT OR REPLACE INTO cursor (only, taken) VALUES (1, ?)")
            .bind(update.id())
            .execute(&mut *transaction)
            .await?;
        transaction.commit().await?;
        self.newest.send_replace(update.id());

        Ok(())
    }

    pub async fn keep_sent(&self, message: MessageKey, shopper: &Shopper) -> Result<(), Error> {
        sqlx::query("INSERT OR REPLACE INTO messages (chat, number, shopper) VALUES (?, ?, ?)")
            .bind(message.chat())
            .bind(message.number())
            .bind(shopper.name())
            .execute(&self.pool)
            .await?;

        Ok(())
    }

    // as Telegram does: asking from an update on confirms every one before it, and the rest come again until confirmed
    pub async fn updates_from(
        &self,
        shopper: &Shopper,
        offset: i64,
        wait: Duration,
    ) -> Result<Vec<Value>, Error> {
        sqlx::query("DELETE FROM updates WHERE shopper = ? AND id < ?")
            .bind(shopper.name())
            .bind(offset)
            .execute(&self.pool)
            .await?;

        let mut newest = self.newest.subscribe();
        let waited = tokio::time::sleep(wait);
        tokio::pin!(waited);
        loop {
            newest.borrow_and_update();
            let bodies = sqlx::query_scalar::<_, String>(
                "SELECT body FROM updates WHERE shopper = ? ORDER BY id LIMIT 100",
            )
            .bind(shopper.name())
            .fetch_all(&self.pool)
            .await?;
            if !bodies.is_empty() {
                let bodies = bodies.iter().map(|body| serde_json::from_str(body));
                return Ok(bodies.collect::<Result<_, _>>()?);
            }

            tokio::select! {
                changed = newest.changed() => if changed.is_err() { return Ok(Vec::new()) },
                () = &mut waited => return Ok(Vec::new()),
            }
        }
    }
}
