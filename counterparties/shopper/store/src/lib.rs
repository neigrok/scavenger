pub mod answers;
pub mod batches;
pub mod buying_documents;
pub mod checks;
pub mod choices;
pub mod choosing_documents;
pub mod cursor;
pub mod documents;
pub mod entries;
pub mod facts;
pub mod kinds;
pub mod listings;
pub mod messages;
pub mod notices;
pub mod offer_sheets;
pub mod people;
pub mod purchases;
pub mod seller_answers;
pub mod sessions;
pub mod task_live_messages;
pub mod task_reports;
pub mod task_searches;
pub mod task_showings;
pub mod tasks;
pub mod watch_schedules;

use std::path::Path;

use log::LevelFilter;
use shopper_actions::repositories::StoreError;
use sqlx::ConnectOptions;
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use std::time::Duration;

use crate::answers::AnswerStore;
use crate::batches::BatchStore;
use crate::checks::CheckStore;
use crate::choices::ChoiceStore;
use crate::cursor::CursorStore;
use crate::entries::EntryStore;
use crate::facts::FactStore;
use crate::kinds::KindStore;
use crate::listings::ListingStore;
use crate::messages::MessageStore;
use crate::notices::NoticeStore;
use crate::people::PersonStore;
use crate::purchases::PurchaseStore;
use crate::seller_answers::SellerAnswerStore;
use crate::sessions::SessionStore;
use crate::task_live_messages::TaskLiveMessageStore;
use crate::task_reports::TaskReportStore;
use crate::task_searches::TaskSearchStore;
use crate::task_showings::TaskShowingStore;
use crate::tasks::TaskStore;
use crate::watch_schedules::WatchScheduleStore;

// the shopper's own SQLite file, with the chats of every bot it talked through
pub struct Database {
    pool: SqlitePool,
}

impl Database {
    pub async fn open(path: &Path) -> Result<Self, StoreError> {
        let doing = format!("open {}", path.display());
        let failed = |error: &dyn std::error::Error| StoreError::new(&doing, &error.to_string());

        if let Some(folder) = path.parent()
            && !folder.as_os_str().is_empty()
        {
            std::fs::create_dir_all(folder).map_err(|error| failed(&error))?;
        }

        // a statement earns a warning once it is slow enough to hold up all that waits on it
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .log_slow_statements(LevelFilter::Warn, Duration::from_secs(10));

        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(options)
            .await
            .map_err(|error| failed(&error))?;

        sqlx::migrate!("./migrations").run(&pool).await.map_err(|error| failed(&error))?;

        Ok(Self { pool })
    }

    pub fn messages(&self) -> MessageStore {
        MessageStore::new(self.pool.clone())
    }

    pub fn people(&self) -> PersonStore {
        PersonStore::new(self.pool.clone())
    }

    pub fn answers(&self) -> AnswerStore {
        AnswerStore::new(self.pool.clone())
    }

    pub fn choices(&self) -> ChoiceStore {
        ChoiceStore::new(self.pool.clone())
    }

    pub fn purchases(&self) -> PurchaseStore {
        PurchaseStore::new(self.pool.clone())
    }

    pub fn kinds(&self) -> KindStore {
        KindStore::new(self.pool.clone())
    }

    pub fn checks(&self) -> CheckStore {
        CheckStore::new(self.pool.clone())
    }

    pub fn seller_answers(&self) -> SellerAnswerStore {
        SellerAnswerStore::new(self.pool.clone())
    }

    pub fn batches(&self) -> BatchStore {
        BatchStore::new(self.pool.clone())
    }

    pub fn cursor(&self) -> CursorStore {
        CursorStore::new(self.pool.clone())
    }

    pub fn sessions(&self) -> SessionStore {
        SessionStore::new(self.pool.clone())
    }

    pub fn entries(&self) -> EntryStore {
        EntryStore::new(self.pool.clone())
    }

    pub fn notices(&self) -> NoticeStore {
        NoticeStore::new(self.pool.clone())
    }

    pub fn facts(&self) -> FactStore {
        FactStore::new(self.pool.clone())
    }

    pub fn tasks(&self) -> TaskStore {
        TaskStore::new(self.pool.clone())
    }

    pub fn task_searches(&self) -> TaskSearchStore {
        TaskSearchStore::new(self.pool.clone())
    }

    pub fn listings(&self) -> ListingStore {
        ListingStore::new(self.pool.clone())
    }

    pub fn task_reports(&self) -> TaskReportStore {
        TaskReportStore::new(self.pool.clone())
    }

    pub fn task_live_messages(&self) -> TaskLiveMessageStore {
        TaskLiveMessageStore::new(self.pool.clone())
    }

    pub fn task_showings(&self) -> TaskShowingStore {
        TaskShowingStore::new(self.pool.clone())
    }

    pub fn watch_schedules(&self) -> WatchScheduleStore {
        WatchScheduleStore::new(self.pool.clone())
    }
}
