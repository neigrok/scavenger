use shopper_actions::purchases::PurchaseTables;
use shopper_actions::repositories::Batches;
use shopper_actions::tasks::TaskTables;
use shopper_actions::tasks::due::DueTasks;
use shopper_domain::batch::{Batch, Write};
use shopper_domain::message::{MessageId, MessageNumber};
use shopper_domain::notice::NewNotice;
use shopper_domain::people::{Person, TelegramId};
use shopper_domain::session::{Session, SessionId};
use shopper_domain::task::{Task, TaskId};
use shopper_store::Database;
use shopper_store::checks::CheckStore;
use shopper_store::choices::ChoiceStore;
use shopper_store::kinds::KindStore;
use shopper_store::listings::ListingStore;
use shopper_store::purchases::PurchaseStore;
use shopper_store::seller_answers::SellerAnswerStore;
use shopper_store::task_reports::TaskReportStore;
use shopper_store::task_searches::TaskSearchStore;
use shopper_store::tasks::TaskStore;
use shopper_store::watch_schedules::WatchScheduleStore;
use tempfile::TempDir;
use time::OffsetDateTime;
use uuid::Uuid;

// what a task is worked with, for its tables to borrow
pub struct TaskStores {
    pub tasks: TaskStore,
    pub searches: TaskSearchStore,
    pub listings: ListingStore,
    pub reports: TaskReportStore,
    pub schedules: WatchScheduleStore,
    pub purchases: PurchaseStore,
    pub choices: ChoiceStore,
    pub kinds: KindStore,
    pub checks: CheckStore,
    pub seller_answers: SellerAnswerStore,
}

impl TaskStores {
    pub fn new(database: &Database) -> Self {
        Self {
            tasks: database.tasks(),
            searches: database.task_searches(),
            listings: database.listings(),
            reports: database.task_reports(),
            schedules: database.watch_schedules(),
            purchases: database.purchases(),
            choices: database.choices(),
            kinds: database.kinds(),
            checks: database.checks(),
            seller_answers: database.seller_answers(),
        }
    }

    pub fn tables(&self) -> TaskTables<'_> {
        TaskTables::new(
            &self.tasks,
            &self.searches,
            &self.listings,
            &self.reports,
            &self.schedules,
            PurchaseTables::new(
                &self.purchases,
                &self.choices,
                &self.kinds,
                &self.checks,
                &self.seller_answers,
            ),
        )
    }
}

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
