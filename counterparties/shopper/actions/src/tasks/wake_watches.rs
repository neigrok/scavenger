use shopper_domain::batch::{Batch, Write};
use shopper_domain::choosing::choice::Choice;
use shopper_domain::choosing::sheet::Sheet;
use shopper_domain::listing::Listing;
use shopper_domain::notice::NewNotice;
use shopper_domain::people::Person;
use shopper_domain::session::SessionId;
use shopper_domain::task::Task;
use time::OffsetDateTime;
use tracing::warn;

use crate::choosing::offer_queries::{OfferQueries, QueryError};
use crate::purchases::read_purchase::ReadPurchase;
use crate::repositories::{Batches, CommitError, PersonRepository, StoreError};
use crate::tasks::TaskTables;

// wakes a watching task once what its looks brought has gathered for a while
pub struct WakeWatches<'a> {
    tables: TaskTables<'a>,
    queries: &'a dyn OfferQueries,
    people: &'a dyn PersonRepository,
    batches: &'a dyn Batches,
}

impl<'a> WakeWatches<'a> {
    pub fn new(
        tables: TaskTables<'a>,
        queries: &'a dyn OfferQueries,
        people: &'a dyn PersonRepository,
        batches: &'a dyn Batches,
    ) -> Self {
        Self {
            tables,
            queries,
            people,
            batches,
        }
    }

    pub async fn run(&self, now: OffsetDateTime) -> Result<usize, StoreError> {
        let waking = self.tables.tasks.waking_watch(now).await?;
        let mut woken = 0;

        for task in waking {
            let listings = self.tables.listings.by_task(task.id()).await?;
            let new = listings
                .iter()
                .map(|listing| listing.number().value())
                .filter(|number| *number > task.watch_from())
                .collect::<Vec<_>>();
            let newest = new.iter().copied().max().unwrap_or(task.watch_from());

            let mut batch = Batch::new();
            batch.write(Write::ChangedTask(task.clone().looked(newest)));
            let choice = self.tables.bought.choices.find(task.id()).await?;
            let news = match choice {
                Some(choice) => self.found_by_query(choice, &listings, &new, &mut batch).await?,
                None => self.news(&task, &new).await?,
            };
            if let Some(news) = news {
                let person = self.people.find(task.person()).await?;
                let owner = person.as_ref().map_or("the shopper", Person::name);
                let told = format!("(Not from {owner}: {news})");
                let session = SessionId::task(task.id().uuid());
                batch.write(Write::Notice(NewNotice::progress(session, &told, now)));
            }

            match self.batches.commit(&batch).await {
                Ok(()) => woken += 1,
                Err(CommitError::OutdatedTask(_) | CommitError::OutdatedChoice(_)) => {}
                Err(e) => return Err(StoreError::new("wake a watch", &e.to_string())),
            }
        }

        Ok(woken)
    }

    // what is worth waking a task for: once it advised an offer, only another that leads past it, whether it is new or
    // asks less than before. The ranking says so, and no model is asked
    async fn news(&self, task: &Task, new: &[u32]) -> Result<Option<String>, StoreError> {
        let reports = self.tables.reports.by_task(task.id()).await?;
        let advice = reports.iter().rev().find_map(|report| report.body().advice());

        if let Some(advice) = advice {
            let reading = ReadPurchase::new(self.tables).run(task.id()).await?;
            let Ok(ranking) = reading.ranking() else {
                return Ok(None);
            };
            let Some(lead) = ranking.places().first().filter(|_| advice.is_beaten(&ranking)) else {
                return Ok(None);
            };

            return Ok(Some(format!(
                "{} leads now with {} of 100, past what you advised. Have the finalists checked, and advise anew if it \
                 still leads then; if it doesn't, end your turn.",
                reading.title(lead.listing()),
                lead.score().value()
            )));
        }

        Ok(new_ones(new))
    }

    // what is worth waking an agent that chooses for: the offers the query it left finds now and hadn't before. No model
    // is asked. One that never advised, or whose query no longer runs, is told of all that is new
    async fn found_by_query(
        &self,
        choice: Choice,
        listings: &[Listing],
        new: &[u32],
        batch: &mut Batch,
    ) -> Result<Option<String>, StoreError> {
        let Some(wake) = choice.wake() else {
            return Ok(new_ones(new));
        };
        let found = match self.queries.ask(&Sheet::offers(listings), wake.query()).await {
            Ok(found) => found.numbers().unwrap_or_default(),
            Err(QueryError::Refused(reason)) => {
                warn!(task = %choice.task(), reason, "what a watch wakes on can't be asked any more");
                return Ok(new_ones(new));
            }
            Err(QueryError::Store(error)) => return Err(error),
        };

        let (choice, news) = choice.woken_by(&found);
        if news.is_empty() {
            return Ok(None);
        }
        batch.write(Write::ChangedChoice(choice));
        let news = listings.iter().filter(|listing| news.contains(&listing.number()));
        let news = news.map(|listing| {
            let price = listing.offer().price().map_or("no price".to_owned(), ToString::to_string);
            format!(
                "#{} \"{}\", {price}",
                listing.number().value(),
                listing.title()
            )
        });

        Ok(Some(format!(
            "your query wakes_on finds now, and didn't before: {}. Read them whole, and advise anew only if one is a \
             better buy than what you told; if none is, end your turn.",
            news.collect::<Vec<_>>().join("; ")
        )))
    }
}

fn new_ones(new: &[u32]) -> Option<String> {
    if new.is_empty() {
        return None;
    }
    let numbers = new.iter().map(|number| format!("#{number}")).collect::<Vec<_>>().join(", ");

    Some(format!(
        "new while watching: {numbers}. Report the ones that would do; if none would, end your turn."
    ))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use shopper_domain::buying::advice::{AdviceDraft, AdvisedDraft};
    use shopper_domain::buying::check::{Check, Checked};
    use shopper_domain::buying::criteria::{Comparison, Concern, Criteria, Scale, Score, Wish};
    use shopper_domain::buying::offer::{Currency, Offer};
    use shopper_domain::buying::purchase::Purchase;
    use shopper_domain::buying::value::{Number, Value, Variable};
    use shopper_domain::listing::{FindingPlace, ItemId, Listing, ListingNumber};
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::people::TelegramId;
    use shopper_domain::search::{CounterpartyId, OrderId};
    use shopper_domain::task::TaskId;
    use shopper_domain::watch::WatchCadence;
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;
    use crate::purchases::advise::Advise;
    use crate::testing::{FakeErrands, FakeOfferQueries};

    #[tokio::test]
    async fn a_watching_purchase_is_woken_only_by_an_offer_that_leads_past_the_one_it_advised() {
        let store = FakeErrands::new();
        let john = Person::new("John Doe", TelegramId::new(100));
        let asked = MessageId::new(TelegramId::new(1), john.telegram(), MessageNumber::new(1));
        let now = datetime!(2026-01-01 10:00 UTC);
        let id = TaskId::new(Uuid::from_u128(1));
        let sofa = |number: u32, softness: f64| {
            let shop = CounterpartyId::new("big-shop");
            let place = FindingPlace::new(OrderId::new(Uuid::from_u128(2)), u64::from(number));
            let item = ItemId::found(&shop, None, place);
            let softness = (Variable::new("softness"), Value::number(softness));

            Listing::new(
                id,
                ListingNumber::new(number),
                item,
                shop,
                place,
                "Big sofa",
                None,
            )
            .with_offer(Offer::new(None, BTreeMap::from([softness])))
        };
        let scale = Scale::Even {
            nothing: Number::new(0.0),
            full: Number::new(100.0),
        };
        let criteria = Criteria::new(
            Currency::new("AED"),
            Vec::new(),
            vec![Wish::new(
                Concern::Fit,
                Variable::new("softness"),
                10,
                scale,
                "to nap on",
            )],
            Comparison::default(),
            Vec::new(),
            Number::new(1.0),
            Score::new(70),
        );

        let first = sofa(1, 80.0);
        let read = Checked::new(Vec::new(), Vec::new());
        let task = Task::new(id, john.telegram(), "A sofa", "Soft", asked);
        let purchase = Purchase::new(id).decided_by(criteria.unwrap());
        let mut batch = Batch::new();
        batch.write(Write::NewPerson(john));
        batch.write(Write::NewTask(task));
        batch.write(Write::NewPurchase(purchase));
        batch.write(Write::Listing(first.clone()));
        batch.write(Write::Check(Check::new(
            id,
            first.number(),
            first.place(),
            read,
            now,
        )));
        store.commit(&batch).await.unwrap();

        let draft = AdviceDraft {
            words: "Take it".to_owned(),
            lead: Some(AdvisedDraft {
                listing: first.number(),
                name: "Big sofa".to_owned(),
                speaks_for: vec!["It is soft".to_owned()],
                speaks_against: Vec::new(),
                to_ask: Vec::new(),
            }),
            runner_up: None,
            nearest: None,
            ask_first: None,
        };
        Advise::new(store.tables(), &store).run(id, &draft, false, now).await.unwrap();
        let told = store.notices().await.len();

        let reported = store.tasks().await.remove(0);
        let watching = reported.watched(WatchCadence::Daily, now, 1).unwrap();
        let mut batch = Batch::new();
        batch.write(Write::ChangedTask(watching));
        store.commit(&batch).await.unwrap();

        // two looks, the first bringing a harder sofa and the second a softer one
        let queries = FakeOfferQueries::finding(&[]);
        let wake = WakeWatches::new(store.tables(), &queries, &store, &store);
        let mut notices = Vec::new();
        for (number, softness) in [(2, 75.0), (3, 95.0)] {
            let watching = store.tasks().await.remove(0);
            let mut batch = Batch::new();
            batch.write(Write::Listing(sofa(number, softness)));
            batch.write(Write::ChangedTask(watching.waking_at(now)));
            store.commit(&batch).await.unwrap();

            wake.run(now).await.unwrap();
            let words = store.notices().await.into_iter().skip(told);
            notices.push(words.map(|notice| notice.text().to_owned()).collect::<Vec<_>>());
        }

        let woken = "(Not from John Doe: #3 \"Big sofa\" leads now with 95 of 100, past what you advised. Have the \
                     finalists checked, and advise anew if it still leads then; if it doesn't, end your turn.)";
        assert_eq!(notices, [vec![], vec![woken.to_owned()]]);
    }
}
