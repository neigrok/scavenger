use std::collections::HashMap;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::sync::Mutex;

use grammers_session::types::{
    ChannelState, DcOption, PeerId, PeerInfo, UpdateState, UpdatesState,
};
use grammers_session::{BoxFuture, Session, SessionData};
use log::LevelFilter;
use sqlx::ConnectOptions;
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error("the session can't {doing}: {reason}")]
    Store { doing: &'static str, reason: String },
    #[error("the session's memory is poisoned by a panic")]
    Poisoned,
}

// the account's MTProto session in a SQLite file of its own: the file is the account, so it is kept apart
// from the mirror and readable by its owner alone. The datacenters are held in memory as well, since
// Telegram's client reads them without waiting
pub struct StoredSession {
    pool: SqlitePool,
    home_dc: Mutex<i32>,
    dc_options: Mutex<HashMap<i32, DcOption>>,
}

impl StoredSession {
    pub async fn open(path: &Path) -> Result<Self, SessionError> {
        let failed = |doing: &'static str| {
            move |error: &dyn std::error::Error| SessionError::Store {
                doing,
                reason: format!("{}: {error}", path.display()),
            }
        };

        if let Some(folder) = path.parent()
            && !folder.as_os_str().is_empty()
        {
            std::fs::create_dir_all(folder).map_err(|error| failed("make its folder")(&error))?;
        }

        // made private before SQLite opens it, so its journal files are made private too
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(path)
            .map_err(|error| failed("make its file")(&error))?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .map_err(|error| failed("keep its file private")(&error))?;

        let options = SqliteConnectOptions::new()
            .filename(path)
            .journal_mode(SqliteJournalMode::Wal)
            .log_slow_statements(LevelFilter::Warn, Duration::from_secs(10));
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .map_err(|error| failed("open")(&error))?;

        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .map_err(|error| failed("migrate")(&error))?;

        let defaults = SessionData::default();

        let home_dc = sqlx::query_scalar::<_, i32>("SELECT dc_id FROM home_dc")
            .fetch_optional(&pool)
            .await
            .map_err(|error| failed("read its datacenter")(&error))?
            .unwrap_or(defaults.home_dc);

        let rows = sqlx::query_scalar::<_, String>("SELECT option FROM dc_options")
            .fetch_all(&pool)
            .await
            .map_err(|error| failed("read its datacenters")(&error))?;

        let mut dc_options = defaults.dc_options;

        for row in rows {
            let option = serde_json::from_str::<DcOption>(&row)
                .map_err(|error| failed("read a datacenter")(&error))?;

            dc_options.insert(option.id, option);
        }

        Ok(Self {
            pool,
            home_dc: Mutex::new(home_dc),
            dc_options: Mutex::new(dc_options),
        })
    }
}

impl StoredSession {
    // forgets the account: its datacenter, its keys, its peers and its updates' state, as if the file were new
    pub async fn forget(&self) -> Result<(), SessionError> {
        let unforgotten = |error: sqlx::Error| SessionError::Store {
            doing: "forget the account",
            reason: error.to_string(),
        };

        let mut transaction = self.pool.begin().await.map_err(unforgotten)?;

        sqlx::raw_sql(
            "DELETE FROM home_dc; DELETE FROM dc_options; DELETE FROM peers; \
             DELETE FROM updates_state; DELETE FROM channel_states;",
        )
        .execute(&mut *transaction)
        .await
        .map_err(unforgotten)?;

        transaction.commit().await.map_err(unforgotten)?;

        let defaults = SessionData::default();

        *self.home_dc.lock().map_err(|_| SessionError::Poisoned)? = defaults.home_dc;
        *self.dc_options.lock().map_err(|_| SessionError::Poisoned)? = defaults.dc_options;

        Ok(())
    }
}

impl Session for StoredSession {
    type Error = SessionError;

    fn home_dc_id(&self) -> Result<i32, SessionError> {
        let home_dc = self.home_dc.lock().map_err(|_| SessionError::Poisoned)?;

        Ok(*home_dc)
    }

    fn set_home_dc_id(&self, dc_id: i32) -> BoxFuture<'_, Result<(), SessionError>> {
        Box::pin(async move {
            sqlx::query("INSERT INTO home_dc (only, dc_id) VALUES (1, ?) ON CONFLICT (only) DO UPDATE SET dc_id = excluded.dc_id")
                .bind(dc_id)
                .execute(&self.pool)
                .await
                .map_err(|error| SessionError::Store {
                    doing: "keep its datacenter",
                    reason: error.to_string(),
                })?;

            *self.home_dc.lock().map_err(|_| SessionError::Poisoned)? = dc_id;

            Ok(())
        })
    }

    fn dc_option(&self, dc_id: i32) -> Result<Option<DcOption>, SessionError> {
        let dc_options = self.dc_options.lock().map_err(|_| SessionError::Poisoned)?;

        Ok(dc_options.get(&dc_id).cloned())
    }

    fn set_dc_option(&self, dc_option: &DcOption) -> BoxFuture<'_, Result<(), SessionError>> {
        let dc_option = dc_option.clone();

        Box::pin(async move {
            let unkept = |reason: String| SessionError::Store {
                doing: "keep a datacenter",
                reason,
            };
            let option =
                serde_json::to_string(&dc_option).map_err(|error| unkept(error.to_string()))?;

            sqlx::query("INSERT INTO dc_options (dc_id, option) VALUES (?, ?) ON CONFLICT (dc_id) DO UPDATE SET option = excluded.option")
                .bind(dc_option.id)
                .bind(option)
                .execute(&self.pool)
                .await
                .map_err(|error| unkept(error.to_string()))?;

            self.dc_options
                .lock()
                .map_err(|_| SessionError::Poisoned)?
                .insert(dc_option.id, dc_option);

            Ok(())
        })
    }

    fn peer(&self, peer: PeerId) -> BoxFuture<'_, Result<Option<PeerInfo>, SessionError>> {
        Box::pin(async move {
            let unread = |reason: String| SessionError::Store {
                doing: "read a peer",
                reason,
            };

            let query = match peer.bot_api_dialog_id() {
                Some(id) => {
                    sqlx::query_scalar::<_, String>("SELECT info FROM peers WHERE peer_id = ?")
                        .bind(id)
                }
                // the account itself has no dialog id: it is the user Telegram marked as the session's own
                None => sqlx::query_scalar::<_, String>(
                    "SELECT info FROM peers WHERE json_extract(info, '$.User.is_self') = 1 LIMIT 1",
                ),
            };

            let info = query
                .fetch_optional(&self.pool)
                .await
                .map_err(|error| unread(error.to_string()))?;

            info.map(|info| serde_json::from_str::<PeerInfo>(&info))
                .transpose()
                .map_err(|error| unread(error.to_string()))
        })
    }

    // what is known of a peer only grows: a sighting without its access hash keeps the hash known before
    fn cache_peer(&self, peer: PeerInfo) -> BoxFuture<'_, Result<(), SessionError>> {
        Box::pin(async move {
            let unkept = |reason: String| SessionError::Store {
                doing: "keep a peer",
                reason,
            };

            let Some(dialog) = peer.id().bot_api_dialog_id() else {
                unreachable!("a peer Telegram describes always has a dialog id")
            };

            let mut info = self.peer(peer.id()).await?.unwrap_or_else(|| peer.clone());
            info.extend_info(&peer);

            let json = serde_json::to_string(&info).map_err(|error| unkept(error.to_string()))?;

            sqlx::query("INSERT INTO peers (peer_id, info) VALUES (?, ?) ON CONFLICT (peer_id) DO UPDATE SET info = excluded.info")
                .bind(dialog)
                .bind(json)
                .execute(&self.pool)
                .await
                .map_err(|error| unkept(error.to_string()))?;

            Ok(())
        })
    }

    fn updates_state(&self) -> BoxFuture<'_, Result<UpdatesState, SessionError>> {
        Box::pin(async move {
            let unread = |error: sqlx::Error| SessionError::Store {
                doing: "read its updates' state",
                reason: error.to_string(),
            };

            let primary = sqlx::query_as::<_, (i32, i32, i32, i32)>(
                "SELECT pts, qts, date, seq FROM updates_state",
            )
            .fetch_optional(&self.pool)
            .await
            .map_err(unread)?;
            let channels =
                sqlx::query_as::<_, (i64, i32)>("SELECT channel_id, pts FROM channel_states")
                    .fetch_all(&self.pool)
                    .await
                    .map_err(unread)?;

            let (pts, qts, date, seq) = primary.unwrap_or_default();

            Ok(UpdatesState {
                pts,
                qts,
                date,
                seq,
                channels: channels.into_iter().map(|(id, pts)| ChannelState { id, pts }).collect(),
            })
        })
    }

    fn set_update_state(&self, update: UpdateState) -> BoxFuture<'_, Result<(), SessionError>> {
        Box::pin(async move {
            let unkept = |error: sqlx::Error| SessionError::Store {
                doing: "keep its updates' state",
                reason: error.to_string(),
            };
            let primary = "INSERT INTO updates_state (only, pts, qts, date, seq) VALUES (1, ?, ?, ?, ?) \
                           ON CONFLICT (only) DO UPDATE SET pts = excluded.pts, date = excluded.date, seq = excluded.seq";
            let channel = "INSERT INTO channel_states (channel_id, pts) VALUES (?, ?) \
                           ON CONFLICT (channel_id) DO UPDATE SET pts = excluded.pts";

            let mut transaction = self.pool.begin().await.map_err(unkept)?;

            match update {
                UpdateState::All(state) => {
                    sqlx::query(
                        "INSERT INTO updates_state (only, pts, qts, date, seq) VALUES (1, ?, ?, ?, ?) \
                         ON CONFLICT (only) DO UPDATE SET pts = excluded.pts, qts = excluded.qts, \
                         date = excluded.date, seq = excluded.seq",
                    )
                    .bind(state.pts)
                    .bind(state.qts)
                    .bind(state.date)
                    .bind(state.seq)
                    .execute(&mut *transaction)
                    .await
                    .map_err(unkept)?;

                    sqlx::query("DELETE FROM channel_states")
                        .execute(&mut *transaction)
                        .await
                        .map_err(unkept)?;

                    for state in state.channels {
                        sqlx::query(channel)
                            .bind(state.id)
                            .bind(state.pts)
                            .execute(&mut *transaction)
                            .await
                            .map_err(unkept)?;
                    }
                }
                UpdateState::Primary { pts, date, seq } => {
                    sqlx::query(primary)
                        .bind(pts)
                        .bind(0)
                        .bind(date)
                        .bind(seq)
                        .execute(&mut *transaction)
                        .await
                        .map_err(unkept)?;
                }
                UpdateState::Secondary { qts } => {
                    sqlx::query(
                        "INSERT INTO updates_state (only, pts, qts, date, seq) VALUES (1, 0, ?, 0, 0) \
                         ON CONFLICT (only) DO UPDATE SET qts = excluded.qts",
                    )
                    .bind(qts)
                    .execute(&mut *transaction)
                    .await
                    .map_err(unkept)?;
                }
                UpdateState::Channel { id, pts } => {
                    sqlx::query(channel)
                        .bind(id)
                        .bind(pts)
                        .execute(&mut *transaction)
                        .await
                        .map_err(unkept)?;
                }
            }

            transaction.commit().await.map_err(unkept)?;

            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_reopened_session_keeps_its_datacenter_and_updates_state() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("telegram.session");

        let session = StoredSession::open(&path).await.unwrap();

        session.set_home_dc_id(4).await.unwrap();
        session
            .set_update_state(UpdateState::Primary {
                pts: 10,
                date: 20,
                seq: 30,
            })
            .await
            .unwrap();
        session.set_update_state(UpdateState::Secondary { qts: 40 }).await.unwrap();
        session.set_update_state(UpdateState::Channel { id: 1, pts: 50 }).await.unwrap();
        session.set_update_state(UpdateState::Channel { id: 1, pts: 60 }).await.unwrap();

        drop(session);

        let reopened = StoredSession::open(&path).await.unwrap();
        let state = reopened.updates_state().await.unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;

        assert_eq!(reopened.home_dc_id().unwrap(), 4);
        assert_eq!(
            (state.pts, state.qts, state.date, state.seq),
            (10, 40, 20, 30)
        );
        assert_eq!(state.channels, [ChannelState { id: 1, pts: 60 }]);
        assert_eq!(mode, 0o600);
    }

    #[tokio::test]
    async fn the_account_itself_is_found_as_the_user_marked_its_own() {
        let folder = tempfile::tempdir().unwrap();
        let session = StoredSession::open(&folder.path().join("telegram.session")).await.unwrap();
        let account = PeerInfo::User {
            id: 100,
            auth: None,
            bot: Some(false),
            is_self: Some(true),
        };
        let seller = PeerInfo::User {
            id: 200,
            auth: None,
            bot: Some(false),
            is_self: Some(false),
        };

        assert_eq!(session.peer(PeerId::self_user()).await.unwrap(), None);

        session.cache_peer(seller.clone()).await.unwrap();
        session.cache_peer(account.clone()).await.unwrap();

        assert_eq!(
            session.peer(PeerId::self_user()).await.unwrap(),
            Some(account.clone())
        );
        assert_eq!(session.peer(account.id()).await.unwrap(), Some(account));
        assert_eq!(session.peer(seller.id()).await.unwrap(), Some(seller));
    }

    #[tokio::test]
    async fn a_forgotten_session_opens_as_a_new_one() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("telegram.session");
        let session = StoredSession::open(&path).await.unwrap();
        let account = PeerInfo::User {
            id: 100,
            auth: None,
            bot: Some(false),
            is_self: Some(true),
        };

        session.set_home_dc_id(4).await.unwrap();
        session.cache_peer(account.clone()).await.unwrap();
        session.set_update_state(UpdateState::Channel { id: 1, pts: 50 }).await.unwrap();

        session.forget().await.unwrap();
        drop(session);

        let reopened = StoredSession::open(&path).await.unwrap();
        let state = reopened.updates_state().await.unwrap();

        assert_eq!(
            reopened.home_dc_id().unwrap(),
            SessionData::default().home_dc
        );
        assert_eq!(reopened.peer(PeerId::self_user()).await.unwrap(), None);
        assert_eq!(state.channels, []);
    }
}
