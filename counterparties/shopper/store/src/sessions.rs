use async_trait::async_trait;
use shopper_actions::repositories::{CommitError, SessionRepository, StoreError};
use shopper_domain::people::TelegramId;
use shopper_domain::session::{Session, SessionId, SessionState, TurnId};
use sqlx::{SqliteConnection, SqlitePool};
use uuid::Uuid;

pub struct SessionStore {
    pool: SqlitePool,
}

impl SessionStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[derive(sqlx::FromRow)]
struct SessionRow {
    id: String,
    person: i64,
    chapter: u32,
    edition: String,
    state: String,
    turn: Option<String>,
    version: u32,
}

impl SessionRow {
    fn new(session: &Session) -> Result<Self, StoreError> {
        let (state, turn) = match session.state() {
            SessionState::Idle => ("idle", None),
            SessionState::Working { turn } => ("working", Some(turn.uuid().to_string())),
        };

        Ok(Self {
            id: session.id().to_string(),
            person: session.person().value(),
            chapter: session.chapter(),
            edition: session.edition().to_owned(),
            state: state.to_owned(),
            turn,
            version: session.version(),
        })
    }

    fn session(self) -> Result<Session, StoreError> {
        let unreadable = |reason: String| StoreError::new("read a session", &reason);
        let id = SessionId::parse(&self.id)
            .ok_or_else(|| unreadable(format!("its id {:?} is none known", self.id)))?;
        let state = match self.state.as_str() {
            "idle" => {
                if self.turn.is_some() {
                    return Err(unreadable("an idle session holds a turn".to_owned()));
                }
                SessionState::Idle
            }
            "working" => {
                let turn = self
                    .turn
                    .ok_or_else(|| unreadable("a working session holds no turn".to_owned()))?;
                let turn = Uuid::parse_str(&turn)
                    .map_err(|error| unreadable(format!("its turn doesn't read: {error}")))?;
                SessionState::Working {
                    turn: TurnId::new(turn),
                }
            }
            other => return Err(unreadable(format!("its state {other:?} is none known"))),
        };

        Ok(Session::restored(
            id,
            TelegramId::new(self.person),
            self.chapter,
            &self.edition,
            state,
            self.version,
        ))
    }
}

impl SessionStore {
    pub async fn insert(
        connection: &mut SqliteConnection,
        session: &Session,
    ) -> Result<(), CommitError> {
        let row = SessionRow::new(session)?;

        sqlx::query(
            "INSERT INTO sessions (id, person, chapter, edition, state, turn, version) \
             VALUES (?, ?, ?, ?, ?, ?, ?) ON CONFLICT (id) DO NOTHING",
        )
        .bind(row.id)
        .bind(row.person)
        .bind(row.chapter)
        .bind(row.edition)
        .bind(row.state)
        .bind(row.turn)
        .bind(row.version)
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a session", &error.to_string()))?;

        Ok(())
    }

    pub async fn replace(
        connection: &mut SqliteConnection,
        session: &Session,
    ) -> Result<(), CommitError> {
        let row = SessionRow::new(session)?;
        let version = i64::from(session.version());

        let replaced = sqlx::query(
            "UPDATE sessions SET chapter = ?, edition = ?, state = ?, turn = ?, version = ? \
             WHERE id = ? AND version = ?",
        )
        .bind(row.chapter)
        .bind(row.edition)
        .bind(row.state)
        .bind(row.turn)
        .bind(row.version)
        .bind(&row.id)
        .bind(version - 1)
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a changed session", &error.to_string()))?;

        match replaced.rows_affected() {
            0 => Err(CommitError::OutdatedSession(session.id())),
            _ => Ok(()),
        }
    }
}

#[async_trait]
impl SessionRepository for SessionStore {
    async fn find(&self, id: SessionId) -> Result<Option<Session>, StoreError> {
        let row = sqlx::query_as::<_, SessionRow>("SELECT * FROM sessions WHERE id = ?")
            .bind(id.to_string())
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| StoreError::new("find a session", &error.to_string()))?;

        row.map(SessionRow::session).transpose()
    }
}

#[cfg(test)]
mod tests {
    use shopper_actions::repositories::Batches;
    use shopper_domain::batch::{Batch, Write};
    use shopper_domain::session::TurnId;
    use uuid::Uuid;

    use super::*;
    use crate::Database;

    #[tokio::test]
    async fn a_session_is_claimed_once_and_an_outdated_write_is_refused_whole() {
        let folder = tempfile::tempdir().unwrap();
        let database = Database::open(&folder.path().join("shopper.db")).await.unwrap();
        let sessions = database.sessions();
        let batches = database.batches();
        let john = TelegramId::new(100);
        let id = SessionId::chat(john);
        let session = Session::new_chat(john, "edition");
        let turn = TurnId::new(Uuid::from_u128(7));

        let mut batch = Batch::new();
        batch.write(Write::NewSession(session.clone()));
        batches.commit(&batch).await.unwrap();

        let claimed = session.claim(turn).unwrap();
        let mut claim = Batch::new();
        claim.write(Write::ChangedSession(claimed.clone()));
        batches.commit(&claim).await.unwrap();
        let twice = batches.commit(&claim).await;

        let kept = sessions.find(id).await.unwrap().unwrap();
        assert_eq!(kept, claimed);
        assert_eq!(twice, Err(CommitError::OutdatedSession(id)));
    }
}
