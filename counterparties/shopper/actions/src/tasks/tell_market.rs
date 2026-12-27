use std::collections::BTreeMap;

use shopper_domain::batch::{Batch, Write};
use shopper_domain::market::day::MarketDay;
use shopper_domain::notice::NewNotice;
use shopper_domain::session::SessionId;
use shopper_domain::task::TaskState;
use time::OffsetDateTime;

use crate::repositories::{Batches, StoreError};
use crate::tasks::TaskTables;

// tells each person every morning how the market of what they watch did since it was last told: all of theirs at once, so
// their chat agent takes one turn for it
pub struct TellMarket<'a> {
    tables: TaskTables<'a>,
    batches: &'a dyn Batches,
}

impl<'a> TellMarket<'a> {
    pub fn new(tables: TaskTables<'a>, batches: &'a dyn Batches) -> Self {
        Self { tables, batches }
    }

    pub async fn run(&self, now: OffsetDateTime) -> Result<usize, StoreError> {
        let mut due = BTreeMap::<_, Vec<_>>::new();
        for task in self.tables.tasks.open_all().await? {
            let is_due =
                task.market_told_at().is_none_or(|told_at| MarketDay::is_due(told_at, now));

            if task.state() == TaskState::Watching && is_due {
                due.entry(task.person()).or_default().push(task);
            }
        }

        let mut told = 0;
        for (person, tasks) in due {
            let mut batch = Batch::new();
            let mut days = Vec::new();

            for task in tasks {
                // a watch just begun is counted from now on
                if let Some(since) = task.market_told_at() {
                    let shelves = self.tables.shelves.by_task(task.id()).await?;
                    let searches = self.tables.searches.by_task(task.id()).await?;

                    if !shelves.is_empty() {
                        let day = MarketDay::new(&searches, &shelves, since);
                        days.push(format!("\"{}\": {}", task.title(), day.words()));
                    }
                }
                batch.write(Write::ChangedTask(task.market_told(now)));
            }

            if !days.is_empty() {
                let words = format!(
                    "(Automatic notice: the daily count of the market they have you watch. Tell them all of it, \
                     briefly. Gone is sold, taken down, or no longer within what they look for.\n{})",
                    days.join("\n")
                );
                let notice = NewNotice::new(SessionId::chat(person), &words, true, now);
                batch.write(Write::Notice(notice));
            }

            match self.batches.commit(&batch).await {
                Ok(()) => told += usize::from(!days.is_empty()),
                // a task changed meanwhile is told of at the next try
                Err(error) if error.is_outdated() => {}
                Err(error) => return Err(StoreError::new("tell the market", &error.to_string())),
            }
        }

        Ok(told)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use shopper_domain::listing::ItemId;
    use shopper_domain::market::shelf::{Roll, Shelf};
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::people::TelegramId;
    use shopper_domain::search::CounterpartyId;
    use shopper_domain::task::{Task, TaskId};
    use shopper_domain::watch::{WatchCadence, WatchId};
    use time::Duration;
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;
    use crate::testing::FakeErrands;

    #[tokio::test]
    async fn a_person_is_told_once_a_morning_of_all_they_watch_in_one_notice() {
        let store = FakeErrands::new();
        let john = TelegramId::new(100);
        let asked = MessageId::new(TelegramId::new(1), john, MessageNumber::new(1));
        let evening = datetime!(2026-01-01 18:00 UTC);

        let watching = |id: u128, title: &str| {
            Task::new(TaskId::new(Uuid::from_u128(id)), john, title, "Any", asked)
                .reported(false, 0)
                .unwrap()
                .watched(WatchCadence::Daily, evening + Duration::days(30), 0)
                .unwrap()
        };
        let sofa = watching(1, "A sofa");
        let lamp = watching(2, "A lamp");
        // nobody who sells it says all they list
        let poem = watching(3, "A poem");

        let shelf = |task: &Task, items: u128| {
            let items = (1..=items).map(|item| ItemId::new(Uuid::from_u128(item)));
            let looked_at = evening + Duration::hours(1);

            Shelf::new(
                WatchId::new(task.id().uuid()),
                task.id(),
                CounterpartyId::new("big-shop"),
                &Roll::new(items.collect::<BTreeSet<_>>(), true, looked_at),
            )
        };
        let mut batch = Batch::new();
        batch.write(Write::Shelf(shelf(&sofa, 3)));
        batch.write(Write::Shelf(shelf(&lamp, 5)));
        for task in [sofa, lamp, poem] {
            batch.write(Write::NewTask(task));
        }
        store.commit(&batch).await.unwrap();

        let tell = TellMarket::new(store.tables(), &store);
        let begun = tell.run(evening).await.unwrap();
        let at_night = tell.run(datetime!(2026-01-02 4:59 UTC)).await.unwrap();
        let in_the_morning = tell.run(datetime!(2026-01-02 5:00 UTC)).await.unwrap();
        let a_second_later = tell.run(datetime!(2026-01-02 5:00:01 UTC)).await.unwrap();

        let notices = store.notices().await;
        let notices = notices.iter().map(|notice| notice.text()).collect::<Vec<_>>();
        assert_eq!(
            [begun, at_night, in_the_morning, a_second_later],
            [0, 0, 1, 0]
        );
        assert_eq!(
            notices,
            [
                "(Automatic notice: the daily count of the market they have you watch. Tell them all of it, briefly. \
                 Gone is sold, taken down, or no longer within what they look for.\n\
                 \"A sofa\": since 01.01 22:00: 3 ads seen, 0 of them new; 0 ads gone.\n\
                 \"A lamp\": since 01.01 22:00: 5 ads seen, 0 of them new; 0 ads gone.)"
            ]
        );
    }
}
