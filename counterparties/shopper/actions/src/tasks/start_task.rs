use shopper_domain::batch::{Batch, Write};
use shopper_domain::buying::purchase::Purchase;
use shopper_domain::choosing::choice::Choice;
use shopper_domain::message::MessageId;
use shopper_domain::notice::NewNotice;
use shopper_domain::people::Person;
use shopper_domain::session::{Session, SessionId};
use shopper_domain::task::{Task, TaskId};
use time::OffsetDateTime;

use crate::repositories::{Batches, StoreError};
use crate::tasks::TaskTables;
use crate::tasks::task_agent::Buyer;

#[derive(Debug, thiserror::Error)]
pub enum StartTaskError {
    #[error("a task needs a title")]
    BlankTitle,
    #[error("a task needs a brief")]
    BlankBrief,
    #[error(
        "they are buying these already:\n{}\nIf it is one of them, tell that task with tell_task: it keeps all it found and \
         learnt. If it is another thing, start it with the ids of all of these in apart_from",
        .0.iter().map(Task::line).collect::<Vec<_>>().join("\n")
    )]
    BuyingAlready(Vec<Task>),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// what a task is started for
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Aim {
    FindOut,
    // a thing to buy, other than those these tasks buy
    Buy { apart_from: Vec<TaskId> },
}

// one task, or one for each way of buying while they are compared
#[derive(Debug)]
pub enum Started {
    New(Vec<Task>),
    Before(Vec<Task>),
}

// who buys what is asked for now, and the edition of each agent there is
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Buyers {
    buying: Vec<Buyer>,
    ranking_edition: String,
    choosing_edition: String,
}

impl Buyers {
    pub fn new(buying: Vec<Buyer>, ranking_edition: &str, choosing_edition: &str) -> Self {
        Self {
            buying,
            ranking_edition: ranking_edition.to_owned(),
            choosing_edition: choosing_edition.to_owned(),
        }
    }

    fn edition(&self, buyer: Option<Buyer>) -> &str {
        match buyer {
            None | Some(Buyer::Ranking) => &self.ranking_edition,
            Some(Buyer::Choosing) => &self.choosing_edition,
        }
    }
}

pub struct StartTask<'a> {
    tables: TaskTables<'a>,
    batches: &'a dyn Batches,
    buyers: &'a Buyers,
}

impl<'a> StartTask<'a> {
    pub fn new(tables: TaskTables<'a>, batches: &'a dyn Batches, buyers: &'a Buyers) -> Self {
        Self {
            tables,
            batches,
            buyers,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn run(
        &self,
        chat: SessionId,
        call_id: &str,
        person: &Person,
        asked: MessageId,
        title: &str,
        brief: &str,
        aim: &Aim,
        now: OffsetDateTime,
    ) -> Result<Started, StartTaskError> {
        let title = title.trim();
        let brief = brief.trim();
        if title.is_empty() {
            return Err(StartTaskError::BlankTitle);
        }
        if brief.is_empty() {
            return Err(StartTaskError::BlankBrief);
        }

        let buyers = match aim {
            Aim::FindOut => vec![None],
            Aim::Buy { .. } => self.buyers.buying.iter().copied().map(Some).collect(),
        };
        let ids = (0..buyers.len()).map(|index| match index {
            0 => super::task_id(chat, call_id),
            beside => super::task_id(chat, &format!("{call_id}/{beside}")),
        });
        let ids = ids.collect::<Vec<_>>();

        let mut before = Vec::new();
        for id in &ids {
            before.extend(self.tables.tasks.find(*id).await?);
        }
        if !before.is_empty() {
            return Ok(Started::Before(before));
        }

        match aim {
            Aim::FindOut => {}
            Aim::Buy { apart_from } => {
                let mut buying = self.buying(person).await?;
                if !buying.iter().all(|task| apart_from.contains(&task.id())) {
                    buying.retain(|task| !apart_from.contains(&task.id()));
                    return Err(StartTaskError::BuyingAlready(buying));
                }
            }
        }

        let mut batch = Batch::new();
        let mut started = Vec::new();
        for ((id, buyer), letter) in ids.iter().zip(&buyers).zip('A'..) {
            let title = match buyers.len() {
                1 => title.to_owned(),
                _ => format!("{letter} · {title}"),
            };
            let task = Task::new(*id, person.telegram(), &title, brief, asked).asked_at(now);
            let edition = self.buyers.edition(*buyer);
            let session = Session::new_task(SessionId::task(id.uuid()), person.telegram(), edition);
            let notice = NewNotice::new(session.id(), brief, true, now);

            batch.write(Write::NewTask(task.clone()));
            batch.write(Write::NewSession(session));
            batch.write(Write::Notice(notice));
            match buyer {
                None => {}
                Some(Buyer::Ranking) => batch.write(Write::NewPurchase(Purchase::new(*id))),
                Some(Buyer::Choosing) => batch.write(Write::NewChoice(Choice::new(*id))),
            }
            started.push(task);
        }
        self.batches
            .commit(&batch)
            .await
            .map_err(|error| StoreError::new("start a task", &error.to_string()))?;
        Ok(Started::New(started))
    }

    // what they are still after: a task that advised once is told what was wrong with it, and advises anew
    async fn buying(&self, person: &Person) -> Result<Vec<Task>, StoreError> {
        let mut buying = Vec::new();

        for task in self.tables.tasks.of_person(person.telegram(), true).await? {
            let is_bought = self.tables.bought.buyer(task.id()).await?.is_some();
            if is_bought && !task.state().is_over() {
                buying.push(task);
            }
        }

        Ok(buying)
    }
}

#[cfg(test)]
mod tests {
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::notice::NoticeKind;
    use shopper_domain::people::TelegramId;
    use shopper_domain::session::SessionId;
    use shopper_domain::task::TaskState;
    use time::macros::datetime;

    use super::*;
    use crate::repositories::SessionRepository;
    use crate::testing::FakeErrands;

    #[tokio::test]
    async fn starting_a_task_makes_its_session_and_brief_notice_once_for_the_same_call() {
        let store = FakeErrands::new();
        let john = Person::new("John Doe", TelegramId::new(100));
        let asked = MessageId::new(TelegramId::new(1), john.telegram(), MessageNumber::new(4));
        let now = datetime!(2026-12-22 10:00 UTC);
        let buyers = Buyers::new(vec![Buyer::Ranking], "edition", "other edition");
        let start = StartTask::new(store.tables(), &store, &buyers);
        let chat = SessionId::chat(john.telegram());

        let aim = Aim::Buy {
            apart_from: Vec::new(),
        };
        let first = start
            .run(
                chat,
                "call-1",
                &john,
                asked,
                " A family car ",
                " Under 80k ",
                &aim,
                now,
            )
            .await
            .unwrap();
        let again = start
            .run(
                chat,
                "call-1",
                &john,
                asked,
                "A family car",
                "Under 80k",
                &aim,
                now,
            )
            .await
            .unwrap();

        let task = match (first, again) {
            (Started::New(mut started), Started::Before(before)) => {
                assert_eq!(started, before);
                started.remove(0)
            }
            other => panic!("{other:?}"),
        };
        assert_eq!(
            (task.title(), task.brief(), task.state()),
            ("A family car", "Under 80k", TaskState::Working)
        );
        let notices = store.notices().await;
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].kind(), NoticeKind::Words);
        assert_eq!(notices[0].text(), "Under 80k");
        assert_eq!(notices[0].session(), SessionId::task(task.id().uuid()));
        let session = SessionRepository::find(&store, SessionId::task(task.id().uuid())).await;
        assert_eq!(session.unwrap().unwrap().edition(), "edition");
        assert_eq!(store.tasks().await.len(), 1);
    }

    #[tokio::test]
    async fn a_thing_being_bought_is_told_to_its_task_unless_the_new_one_is_said_to_be_another() {
        let store = FakeErrands::new();
        let john = Person::new("John Doe", TelegramId::new(100));
        let asked = MessageId::new(TelegramId::new(1), john.telegram(), MessageNumber::new(4));
        let now = datetime!(2026-12-22 10:00 UTC);
        let buyers = Buyers::new(vec![Buyer::Ranking], "edition", "other edition");
        let start = StartTask::new(store.tables(), &store, &buyers);
        let chat = SessionId::chat(john.telegram());
        let buying = |apart_from: Vec<TaskId>| Aim::Buy { apart_from };

        let car = start
            .run(
                chat,
                "call-1",
                &john,
                asked,
                "A car",
                "Small",
                &buying(Vec::new()),
                now,
            )
            .await
            .unwrap();
        let Started::New(cars) = car else {
            panic!("the car's task was started before");
        };
        let car = &cars[0];
        let refused = start
            .run(
                chat,
                "call-2",
                &john,
                asked,
                "Another car",
                "Safe",
                &buying(Vec::new()),
                now,
            )
            .await
            .map_err(|error| error.to_string());
        start
            .run(
                chat,
                "call-3",
                &john,
                asked,
                "How safe is it",
                "Look",
                &Aim::FindOut,
                now,
            )
            .await
            .unwrap();
        start
            .run(
                chat,
                "call-4",
                &john,
                asked,
                "A sofa",
                "Grey",
                &buying(vec![car.id()]),
                now,
            )
            .await
            .unwrap();

        let tasks = store.tasks().await;
        let titles = tasks.iter().map(Task::title).collect::<Vec<_>>();
        assert_eq!(titles, ["A car", "How safe is it", "A sofa"]);
        assert_eq!(
            refused.err(),
            Some(format!(
                "they are buying these already:\n- {} \"A car\": working\nIf it is one of them, tell that task with \
                 tell_task: it keeps all it found and learnt. If it is another thing, start it with the ids of all of \
                 these in apart_from",
                car.id()
            ))
        );
    }

    #[tokio::test]
    async fn ways_of_buying_that_are_compared_get_a_task_each_and_count_as_one_thing_bought() {
        let store = FakeErrands::new();
        let tables = store.tables();
        let john = Person::new("John Doe", TelegramId::new(100));
        let asked = MessageId::new(TelegramId::new(1), john.telegram(), MessageNumber::new(4));
        let now = datetime!(2026-12-22 10:00 UTC);
        let buyers = Buyers::new(vec![Buyer::Ranking, Buyer::Choosing], "ranks", "chooses");
        let start = StartTask::new(tables, &store, &buyers);
        let chat = SessionId::chat(john.telegram());
        let aim = Aim::Buy {
            apart_from: Vec::new(),
        };

        let started =
            start.run(chat, "1", &john, asked, "A sofa", "Grey", &aim, now).await.unwrap();
        let again = start.run(chat, "1", &john, asked, "A sofa", "Grey", &aim, now).await.unwrap();
        let another = start.run(chat, "2", &john, asked, "A sofa", "Red", &aim, now).await;

        let (Started::New(tasks), Started::Before(before)) = (started, again) else {
            panic!("the first call starts them, and the second finds them");
        };
        assert_eq!(tasks, before);
        let mut worked = Vec::new();
        for task in &tasks {
            let session = SessionId::task(task.id().uuid());
            let session = SessionRepository::find(&store, session).await.unwrap().unwrap();
            let buyer = tables.bought.buyer(task.id()).await.unwrap();
            worked.push((task.title(), session.edition().to_owned(), buyer));
        }
        assert_eq!(
            worked,
            [
                ("A · A sofa", "ranks".to_owned(), Some(Buyer::Ranking)),
                ("B · A sofa", "chooses".to_owned(), Some(Buyer::Choosing)),
            ]
        );
        assert!(matches!(another, Err(StartTaskError::BuyingAlready(buying)) if buying.len() == 2));
    }
}
