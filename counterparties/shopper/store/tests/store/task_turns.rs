use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use llm::conversation::Journal;
use shopper_actions::agent::{Said, TurnFailure};
use shopper_actions::repositories::{NoticeRepository, TaskReportRepository};
use shopper_actions::searches::close_searches::CloseSearches;
use shopper_actions::sessions::SessionTables;
use shopper_actions::tasks::read_task::TaskReading;
use shopper_actions::tasks::report::ReportTask;
use shopper_actions::tasks::take_turn::{TakeTaskTurn, TaskTurnOutcome};
use shopper_actions::tasks::task_agent::{TaskAgent, TaskAgents, TaskTurn};
use shopper_actions::tasks::tell_task::TellTask;
use shopper_domain::batch::Write;
use shopper_domain::entry::Entry;
use shopper_domain::notice::NewNotice;
use shopper_domain::people::Person;
use shopper_domain::search::{CounterpartyId, OrderId, Source, SourceState};
use shopper_domain::task_report::ReportBody;
use shopper_domain::task_search::{Sought, TaskSearch};
use shopper_store::Database;
use time::Duration;
use time::macros::datetime;
use uuid::Uuid;

use crate::seeded::{Seeded, TaskStores};

async fn take_turn(seeded: &Seeded, agent: &dyn TaskAgent) -> TaskTurnOutcome {
    let database = &seeded.database;
    let sessions = database.sessions();
    let entries = database.entries();
    let notices = database.notices();
    let facts = database.facts();
    let stores = TaskStores::new(database);

    TakeTaskTurn::new(
        SessionTables::new(&sessions, &entries, &notices, &facts),
        stores.tables(),
        &database.people(),
        &database.batches(),
        TaskAgents::new(agent, agent),
    )
    .run(seeded.task.id(), datetime!(2026-01-01 10:00 UTC))
    .await
    .unwrap()
}

struct ReportsAsItIsTold<'a> {
    database: &'a Database,
}

#[async_trait]
impl TaskAgent for ReportsAsItIsTold<'_> {
    fn edition(&self) -> &str {
        "edition"
    }

    fn recap(&self, _: &Person, _: &TaskReading, _: &[Entry]) -> String {
        String::new()
    }

    async fn answer(&self, turn: &TaskTurn<'_>, _: &dyn Journal) -> Result<Said, TurnFailure> {
        let stores = TaskStores::new(self.database);
        let batches = self.database.batches();
        let task = turn.task();

        TellTask::new(&stores.tasks, &batches)
            .run(task.person(), task.id(), "only 2015 and newer", turn.now())
            .await
            .unwrap();

        let camry = ReportBody::Words("A 2009 Camry".to_owned());
        ReportTask::new(stores.tables(), &batches).run(task.id(), camry, turn.now()).await.unwrap();

        Ok(Said::new("A note"))
    }
}

#[tokio::test]
async fn words_told_during_a_turn_that_reports_are_read_in_the_next_one() {
    let seeded = Seeded::new(Seeded::task()).await;
    let now = datetime!(2026-01-01 10:00 UTC);
    seeded.notify(seeded.session(), "Under 80k", now).await;
    let agent = ReportsAsItIsTold {
        database: &seeded.database,
    };

    let outcome = take_turn(&seeded, &agent).await;

    let unread = seeded.database.notices().untaken(seeded.session()).await.unwrap();
    let unread = unread.iter().map(|notice| notice.text()).collect::<Vec<_>>();
    assert_eq!(outcome, TaskTurnOutcome::Reported);
    assert_eq!(unread.len(), 1);
    assert!(unread[0].contains("only 2015 and newer"));
    assert_eq!(seeded.due().await, [seeded.task.id()]);
}

struct WaitsAsReportsComeIn<'a> {
    database: &'a Database,
    turns: AtomicUsize,
}

#[async_trait]
impl TaskAgent for WaitsAsReportsComeIn<'_> {
    fn edition(&self) -> &str {
        "edition"
    }

    fn recap(&self, _: &Person, _: &TaskReading, _: &[Entry]) -> String {
        String::new()
    }

    async fn answer(&self, turn: &TaskTurn<'_>, _: &dyn Journal) -> Result<Said, TurnFailure> {
        if self.turns.fetch_add(1, Ordering::SeqCst) == 0 {
            let stores = TaskStores::new(self.database);
            let later = turn.now() + Duration::minutes(4);
            CloseSearches::new(
                stores.tables(),
                &self.database.people(),
                &self.database.batches(),
            )
            .run(later)
            .await
            .unwrap();
        }

        Ok(Said::new("I wait for what owners say."))
    }
}

#[tokio::test]
async fn a_search_over_during_a_turn_that_waits_for_it_is_read_and_not_taken_for_an_idle_end() {
    let seeded = Seeded::new(Seeded::task()).await;
    let now = datetime!(2026-01-01 10:00 UTC);
    seeded.notify(seeded.session(), "Under 80k", now).await;

    let sought = Sought::Report {
        about: "Camry".to_owned(),
        questions: Vec::new(),
        reports: Vec::new(),
    };
    let reddit = Source::new(CounterpartyId::new("reddit"), "Reddit", SourceState::Asked);
    let search = TaskSearch::new(
        OrderId::new(Uuid::from_u128(7)),
        seeded.task.id(),
        sought,
        now,
    )
    .asked(&[reddit]);
    seeded.write(Write::NewSearch(search)).await;
    let agent = WaitsAsReportsComeIn {
        database: &seeded.database,
        turns: AtomicUsize::new(0),
    };

    let outcome = take_turn(&seeded, &agent).await;

    assert_eq!(outcome, TaskTurnOutcome::Continuing);
    assert_eq!(agent.turns.load(Ordering::SeqCst), 1);
    assert_eq!(
        seeded.database.task_reports().by_task(seeded.task.id()).await.unwrap(),
        []
    );
    assert_eq!(seeded.due().await, [seeded.task.id()]);
}

#[tokio::test]
async fn a_reported_task_is_started_again_by_what_it_is_told_and_not_by_what_its_late_searches_bring()
 {
    let seeded = Seeded::new(Seeded::task().reported(false, 0).unwrap()).await;
    let now = datetime!(2026-01-01 10:00 UTC);

    let late = NewNotice::progress(seeded.session(), "The report is in", now);
    seeded.write(Write::Notice(late)).await;
    let after_a_late_search = seeded.due().await;

    seeded.notify(seeded.session(), "only 2015 and newer", now).await;
    let after_words = seeded.due().await;

    assert_eq!(after_a_late_search, []);
    assert_eq!(after_words, [seeded.task.id()]);
}
