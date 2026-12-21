pub mod answers;
pub mod batches;
pub mod candidates;
pub mod cursor;
pub mod documents;
pub mod entries;
pub mod errands;
pub mod facts;
pub mod listings;
pub mod live_messages;
pub mod markets;
pub mod messages;
pub mod notices;
pub mod people;
pub mod sessions;
pub mod showings;
pub mod steps;
pub mod task_live_messages;
pub mod task_reports;
pub mod task_searches;
pub mod tasks;

use std::path::Path;

use log::LevelFilter;
use shopper_actions::repositories::StoreError;
use sqlx::ConnectOptions;
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use std::time::Duration;

use crate::answers::AnswerStore;
use crate::batches::BatchStore;
use crate::cursor::CursorStore;
use crate::entries::EntryStore;
use crate::errands::ErrandStore;
use crate::facts::FactStore;
use crate::listings::ListingStore;
use crate::live_messages::LiveMessageStore;
use crate::markets::MarketStore;
use crate::messages::MessageStore;
use crate::notices::NoticeStore;
use crate::people::PersonStore;
use crate::sessions::SessionStore;
use crate::showings::ShowingStore;
use crate::steps::StepStore;
use crate::task_live_messages::TaskLiveMessageStore;
use crate::task_reports::TaskReportStore;
use crate::task_searches::TaskSearchStore;
use crate::tasks::TaskStore;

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

    pub fn errands(&self) -> ErrandStore {
        ErrandStore::new(self.pool.clone())
    }

    pub fn steps(&self) -> StepStore {
        StepStore::new(self.pool.clone())
    }

    pub fn showings(&self) -> ShowingStore {
        ShowingStore::new(self.pool.clone())
    }

    pub fn live_messages(&self) -> LiveMessageStore {
        LiveMessageStore::new(self.pool.clone())
    }

    pub fn markets(&self) -> MarketStore {
        MarketStore::new(self.pool.clone())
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
}

#[cfg(test)]
mod tests {
    use shopper_actions::repositories::{
        AnswerRepository, ErrandRepository, MessageRepository, StepRepository,
    };
    use shopper_domain::answer::{Answer, AnswerId, Delivery};
    use shopper_domain::errand::ErrandId;
    use shopper_domain::message::{Message, MessageId, MessageNumber};
    use shopper_domain::people::TelegramId;
    use shopper_domain::search::SourceState;
    use shopper_domain::transcript::Transcript;
    use uuid::Uuid;

    use super::*;

    #[tokio::test]
    async fn a_store_kept_for_one_bot_keeps_its_chats_as_that_bots_and_goes_on_with_another() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("shopper.db");
        let john = TelegramId::new(100);
        let message =
            |bot, number| MessageId::new(TelegramId::new(bot), john, MessageNumber::new(number));

        let options = SqliteConnectOptions::new().filename(&path).create_if_missing(true);
        let pool = SqlitePool::connect_with(options).await.unwrap();
        sqlx::migrate!("./migrations").run_to(7, &pool).await.unwrap();
        for old in [
            "INSERT INTO bot (id) VALUES (111)",
            "INSERT INTO messages (person, number, text) VALUES (100, 3, 'Grey'), (100, 1, 'A sofa')",
            "INSERT INTO answers (person, answering, text, delivery, sent_as) VALUES \
             (100, 1, 'Which colour?', 'sent', 2)",
        ] {
            sqlx::query(old).execute(&pool).await.unwrap();
        }
        pool.close().await;

        // the shopper talks through another bot now, which numbers John's chat from 1 again
        let database = Database::open(&path).await.unwrap();
        database.messages().add(&Message::new(message(222, 1), "Or beige")).await.unwrap();
        let transcript = Transcript::new(
            database.messages().recent(john, 40).await.unwrap(),
            database.answers().recent(john, 40).await.unwrap(),
        );

        let messages = database.messages().recent(john, 40).await.unwrap();
        let messages =
            messages.iter().map(|message| (message.id(), message.text())).collect::<Vec<_>>();
        let waiting = transcript.waiting().iter().map(|message| message.text()).collect::<Vec<_>>();
        assert_eq!(
            messages,
            [
                (message(111, 1), "A sofa"),
                (message(111, 3), "Grey"),
                (message(222, 1), "Or beige")
            ]
        );
        assert_eq!(
            database.answers().recent(john, 40).await.unwrap(),
            [Answer::restored(
                AnswerId::new(1),
                message(111, 1),
                "Which colour?",
                None,
                Delivery::Sent(Some(message(111, 2))),
            )]
        );
        assert_eq!(waiting, ["Grey", "Or beige"]);
    }

    #[tokio::test]
    async fn a_store_from_before_answers_were_kept_holds_each_persons_answer_to_their_last_answered_message()
     {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("shopper.db");
        let john = TelegramId::new(100);
        let jane = TelegramId::new(200);

        let options = SqliteConnectOptions::new().filename(&path).create_if_missing(true);
        let pool = SqlitePool::connect_with(options).await.unwrap();
        sqlx::migrate!("./migrations").run_to(1, &pool).await.unwrap();
        for old in [
            "INSERT INTO bot (id) VALUES (111)",
            "INSERT INTO messages (person, number, text, state) VALUES \
             (100, 1, 'A sofa', 'answered'), (100, 2, 'Grey', 'answered'), \
             (100, 3, 'Under 500 AED', 'waiting'), (200, 1, 'A bike', 'waiting')",
        ] {
            sqlx::query(old).execute(&pool).await.unwrap();
        }
        pool.close().await;

        let database = Database::open(&path).await.unwrap();
        let johns_answers = database.answers().recent(john, 40).await.unwrap();
        let johns = Transcript::new(
            database.messages().recent(john, 40).await.unwrap(),
            johns_answers.clone(),
        );
        let janes = Transcript::new(
            database.messages().recent(jane, 40).await.unwrap(),
            database.answers().recent(jane, 40).await.unwrap(),
        );

        let john_waits = johns.waiting().iter().map(|message| message.text()).collect::<Vec<_>>();
        let jane_waits = janes.waiting().iter().map(|message| message.text()).collect::<Vec<_>>();
        assert_eq!(
            johns_answers,
            [Answer::restored(
                AnswerId::new(1),
                MessageId::new(TelegramId::new(111), john, MessageNumber::new(2)),
                "Hi! I'm the shopper, and I'm only starting: soon you'll tell me what you want, and I'll \
                 look for it.",
                None,
                Delivery::Sent(None),
            )]
        );
        assert_eq!(john_waits, ["Under 500 AED"]);
        assert_eq!(jane_waits, ["A bike"]);
    }

    #[tokio::test]
    async fn a_store_of_the_old_searches_opens_without_them_and_with_its_chats() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("shopper.db");
        let john = TelegramId::new(100);

        let options = SqliteConnectOptions::new().filename(&path).create_if_missing(true);
        let pool = SqlitePool::connect_with(options).await.unwrap();
        sqlx::migrate!("./migrations").run_to(4, &pool).await.unwrap();
        for old in [
            "INSERT INTO bot (id) VALUES (111)",
            "INSERT INTO messages (person, number, text) VALUES (100, 1, 'A sofa')",
            "INSERT INTO answers (person, answering, text, delivery) VALUES (100, 1, 'Which colour?', 'sent')",
            "INSERT INTO requests (id, person, terms, notes, state, revision, runs, latest_change, version) \
             VALUES ('old', 100, '{}', '', 'searching', 1, 1, 'taken', 1)",
        ] {
            sqlx::query(old).execute(&pool).await.unwrap();
        }
        pool.close().await;

        let database = Database::open(&path).await.unwrap();

        let answers = database.answers().recent(john, 40).await.unwrap();
        let messages = database.messages().recent(john, 40).await.unwrap();
        assert_eq!(
            answers.iter().map(Answer::text).collect::<Vec<_>>(),
            ["Which colour?"]
        );
        assert_eq!(messages.len(), 1);
        assert_eq!(database.errands().recent(john, 40).await.unwrap(), []);
        assert_eq!(database.steps().open().await.unwrap(), []);
    }

    #[tokio::test]
    async fn a_store_from_before_research_keeps_its_errands_with_their_steps_and_what_refers_to_them()
     {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("shopper.db");
        let sofa = "00000000-0000-0000-0000-000000000001";
        let goal = r#"{"title":"A sofa","wants":[{"number":1,"name":"grey sofa","terms":"{}","revision":1}],"checks":[],"notes":"","revision":1}"#;

        let options = SqliteConnectOptions::new().filename(&path).create_if_missing(true);
        let pool = SqlitePool::connect_with(options).await.unwrap();
        sqlx::migrate!("./migrations").run_to(8, &pool).await.unwrap();
        for old in [
            "INSERT INTO errands (id, person, goal, searches, stage, wakes_at, started_at, version) \
             VALUES (?1, 100, ?2, '[]', 'searching', 1767261600000, 1767261600000, 1)",
            "INSERT INTO steps (id, errand, person, work, order_id, state, tries, due_at, version) \
             VALUES ('00000000-0000-0000-0000-000000000002', ?1, 100, 'ask', \
             '00000000-0000-0000-0000-000000000003', 'due', 0, 1767261600000, 1)",
            "INSERT INTO candidates (errand, number, item, finder, found_order, found_slot, title, orders) \
             VALUES (?1, 1, '00000000-0000-0000-0000-000000000004', 'big-shop', \
             '00000000-0000-0000-0000-000000000003', 1, 'Grey sofa', '[]')",
        ] {
            let old = match old.contains("?2") {
                true => sqlx::query(old).bind(sofa).bind(goal),
                false => sqlx::query(old).bind(sofa),
            };
            old.execute(&pool).await.unwrap();
        }
        pool.close().await;

        let database = Database::open(&path).await.unwrap();
        let id = ErrandId::new(Uuid::parse_str(sofa).unwrap());
        let errand = database.errands().find(id).await.unwrap().unwrap();
        let steps = database.steps().open().await.unwrap();
        let stray = "INSERT INTO candidates (errand, number, item, counterparty, found_order, found_slot, title, orders) \
                     VALUES ('nobody', 1, 'item', 'big-shop', 'order', 1, 'Blue sofa', '[]')";
        let refused = sqlx::query(stray).execute(&database.pool).await;

        assert_eq!(errand.goal().title(), "A sofa");
        assert_eq!(errand.goal().brief(), "");
        assert_eq!(errand.research(), None);
        assert_eq!(errand.candidates().len(), 1);
        assert_eq!(
            steps.iter().map(|step| step.work().name()).collect::<Vec<_>>(),
            ["ask"]
        );
        assert!(refused.is_err());
    }

    #[tokio::test]
    async fn a_store_from_before_counterparties_reads_each_search_with_the_counterparties_it_asked()
    {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("shopper.db");
        let sofa = "00000000-0000-0000-0000-000000000001";
        let goal = r#"{"title":"A sofa","wants":[{"number":1,"name":"grey sofa","terms":"{}","revision":1}],"checks":[],"notes":"","revision":1}"#;
        let searches = r#"[{"order":"00000000-0000-0000-0000-000000000002","want":1,"revision":1,"state":"open","sources":[{"finder":"big-shop","title":"Big shop","state":"done"},{"finder":"small-shop","title":"Small shop","state":{"failing":{"reason":"a \"finder\": key in its words"}}}],"placed_at":1767261600000},{"order":"00000000-0000-0000-0000-000000000003","want":1,"revision":1,"state":"due","sources":[],"placed_at":1767261600000}]"#;

        let options = SqliteConnectOptions::new().filename(&path).create_if_missing(true);
        let pool = SqlitePool::connect_with(options).await.unwrap();
        sqlx::migrate!("./migrations").run_to(10, &pool).await.unwrap();
        sqlx::query(
            "INSERT INTO errands (id, person, goal, searches, stage, wakes_at, started_at, version) \
             VALUES (?1, 100, ?2, ?3, 'searching', 1767261600000, 1767261600000, 1)",
        )
        .bind(sofa)
        .bind(goal)
        .bind(searches)
        .execute(&pool)
        .await
        .unwrap();
        pool.close().await;

        let database = Database::open(&path).await.unwrap();
        let id = ErrandId::new(Uuid::parse_str(sofa).unwrap());
        let errand = database.errands().find(id).await.unwrap().unwrap();

        let sources = errand
            .searches()
            .iter()
            .map(|search| {
                search
                    .sources()
                    .iter()
                    .map(|source| {
                        (
                            source.counterparty().as_str(),
                            source.title(),
                            source.state().clone(),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        assert_eq!(
            sources,
            [
                vec![
                    ("big-shop", "Big shop", SourceState::Done),
                    (
                        "small-shop",
                        "Small shop",
                        SourceState::Failing {
                            reason: "a \"finder\": key in its words".to_string()
                        }
                    ),
                ],
                vec![],
            ]
        );
    }
}
