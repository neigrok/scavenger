use shopper_actions::repositories::Batches;
use shopper_actions::tasks::due::DueTasks;
use shopper_domain::batch::{Batch, Write};
use shopper_domain::message::{MessageId, MessageNumber};
use shopper_domain::notice::NewNotice;
use shopper_domain::people::{Person, TelegramId};
use shopper_domain::session::{Session, SessionId};
use shopper_domain::task::{Task, TaskId};
use shopper_store::Database;
use tempfile::TempDir;
use time::OffsetDateTime;
use uuid::Uuid;

// a database in a folder of its own, with John Doe, their chat and one task told its brief
pub struct Seeded {
    pub database: Database,
    pub john: Person,
    pub task: Task,
    _folder: TempDir,
}

impl Seeded {
    pub fn task() -> Task {
        let john = TelegramId::new(100);
        let asked = MessageId::new(TelegramId::new(1), john, MessageNumber::new(4));

        Task::new(
            TaskId::new(Uuid::from_u128(1)),
            john,
            "A car",
            "Under 80k",
            asked,
        )
    }

    pub async fn new(task: Task) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let database = Database::open(&folder.path().join("shopper.db")).await.unwrap();
        let john = Person::new("John Doe", task.person());

        let mut batch = Batch::new();
        batch.write(Write::NewPerson(john.clone()));
        batch.write(Write::NewTask(task.clone()));
        batch.write(Write::NewSession(Session::new_chat(
            john.telegram(),
            "edition",
        )));
        batch.write(Write::NewSession(Session::new_task(
            SessionId::task(task.id().uuid()),
            john.telegram(),
            "edition",
        )));
        database.batches().commit(&batch).await.unwrap();

        Self {
            database,
            john,
            task,
            _folder: folder,
        }
    }

    pub fn session(&self) -> SessionId {
        SessionId::task(self.task.id().uuid())
    }

    pub async fn write(&self, write: Write) {
        let mut batch = Batch::new();
        batch.write(write);

        self.database.batches().commit(&batch).await.unwrap();
    }

    pub async fn notify(&self, session: SessionId, text: &str, now: OffsetDateTime) {
        self.write(Write::Notice(NewNotice::new(session, text, true, now))).await;
    }

    pub async fn due(&self) -> Vec<TaskId> {
        DueTasks::new(&self.database.tasks()).run().await.unwrap()
    }
}
