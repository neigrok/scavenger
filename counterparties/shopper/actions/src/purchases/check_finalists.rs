use std::collections::BTreeSet;

use counterparty::placing::port::{Broker, BrokerError};
use futures_util::{FutureExt, StreamExt, stream};
use shopper_domain::batch::{Batch, Write};
use shopper_domain::buying::check::Check;
use shopper_domain::buying::criteria::Criteria;
use shopper_domain::buying::omission::Stage;
use shopper_domain::buying::purchase::Undecided;
use shopper_domain::buying::ranking::Place;
use shopper_domain::listing::{Listing, ListingNumber};
use shopper_domain::task::TaskId;
use time::OffsetDateTime;
use tracing::warn;

use crate::findings::Findings;
use crate::purchases::checker::{Checker, CheckerError, Finalist};
use crate::purchases::critic::Critic;
use crate::purchases::rank_offers::RankOffers;
use crate::purchases::read_criteria::{ReadCriteria, ReadCriteriaError};
use crate::purchases::read_purchase::{PurchaseReading, ReadPurchase};
use crate::repositories::{Batches, StoreError};
use crate::sessions::SessionTables;
use crate::tasks::TaskTables;

#[derive(Debug, thiserror::Error)]
pub enum CheckFinalistsError {
    #[error(transparent)]
    Undecided(#[from] Undecided),
    #[error("no offer is within the limits, so there is none to read")]
    NoFinalists,
    #[error("none of the finalists could be read: {0}")]
    Unread(#[from] CheckerError),
    #[error(transparent)]
    Criteria(#[from] ReadCriteriaError),
    #[error(transparent)]
    Broker(#[from] BrokerError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// has the leading offers read whole by someone who doesn't choose between them, and those their sellers could put in the
// lead, and ranks them anew by what comes of it, until all an advice may name have been read. Then the criteria are read
// again beside the offers they come to
pub struct CheckFinalists<'a> {
    tables: TaskTables<'a>,
    sessions: SessionTables<'a>,
    broker: &'a dyn Broker,
    checker: &'a dyn Checker,
    critic: &'a dyn Critic,
    batches: &'a dyn Batches,
}

impl<'a> CheckFinalists<'a> {
    // enough that a few of them may fall and one read still leads
    const FINALISTS: usize = 20;
    // those that must have been read, as an advice may name them, beside the first to ask about
    const LEADING: usize = 3;
    // an ad's own words often say what its seller left unticked, which settles it without asking
    const ASKS: usize = 8;
    const ROUNDS: usize = 4;
    const AT_ONCE: usize = 8;

    pub fn new(
        tables: TaskTables<'a>,
        sessions: SessionTables<'a>,
        broker: &'a dyn Broker,
        checker: &'a dyn Checker,
        critic: &'a dyn Critic,
        batches: &'a dyn Batches,
    ) -> Self {
        Self {
            tables,
            sessions,
            broker,
            checker,
            critic,
            batches,
        }
    }

    pub async fn run(
        &self,
        task: TaskId,
        now: OffsetDateTime,
    ) -> Result<String, CheckFinalistsError> {
        let mut told = Vec::new();

        for round in 0..Self::ROUNDS {
            let reading = ReadPurchase::new(self.tables).run(task).await?;
            let ranking = reading.ranking()?;
            let Some(criteria) = reading.purchase().criteria() else {
                return Err(Undecided.into());
            };
            if ranking.places().is_empty() {
                return Err(CheckFinalistsError::NoFinalists);
            }

            let prospects = reading.prospects(&ranking)?;
            let unread = |leading: usize, asks: usize| {
                let leading = ranking.places().iter().take(leading);
                let asks = prospects.asks().iter().take(asks);
                let asks = asks.filter_map(|ask| ranking.place(ask.listing()));
                let unread = leading.chain(asks).filter(|place| !place.is_checked());

                unread.map(Place::listing).collect::<BTreeSet<_>>()
            };
            let is_settled = unread(Self::LEADING, 1).is_empty();
            if round > 0 && is_settled {
                break;
            }

            let finalists = unread(Self::FINALISTS, Self::ASKS);
            if finalists.is_empty() {
                break;
            }
            let checks = self.read(&reading, criteria, &finalists, now).await?;

            let mut batch = Batch::new();
            for check in checks {
                told.push(format!(
                    "{}: {}",
                    reading.title(check.listing()),
                    check.checked().words()
                ));
                batch.write(Write::Check(check));
            }
            self.batches
                .commit(&batch)
                .await
                .map_err(|error| StoreError::new("keep the checks", &error.to_string()))?;
        }

        let purchase = ReadCriteria::new(self.tables, self.sessions, self.critic, self.batches)
            .run(task, Stage::Finalists)
            .await?;
        let reading = ReadPurchase::new(self.tables).run(task).await?;
        let ranking = reading.ranking()?;
        let told = match told.as_slice() {
            [] => "The finalists had all been read whole before.".to_owned(),
            told => format!(
                "Read whole, beside what was believed of them:\n{}",
                told.join("\n")
            ),
        };

        Ok(format!(
            "{told}\n\nThe criteria: {}\n\nThe ranking now:\n{}",
            ReadCriteria::words(&purchase),
            RankOffers::words(&reading, &ranking, &[])?
        ))
    }

    // one that can't be read holds up no other; when none can be, that is the answer
    async fn read(
        &self,
        reading: &PurchaseReading,
        criteria: &Criteria,
        finalists: &BTreeSet<ListingNumber>,
        now: OffsetDateTime,
    ) -> Result<Vec<Check>, CheckFinalistsError> {
        let mut reads = Vec::new();
        for number in finalists {
            if let Some(listing) = reading.listing(*number) {
                reads.push(self.read_whole(reading, criteria, listing, now).boxed());
            }
        }
        let results = stream::iter(reads).buffered(Self::AT_ONCE).collect::<Vec<_>>().await;

        let mut checks = Vec::new();
        let mut failure = None;
        for result in results {
            match result {
                Ok(check) => checks.push(check),
                Err(error) => {
                    warn!(task = %reading.purchase().task(), %error, "a finalist isn't read whole");
                    failure = Some(error);
                }
            }
        }

        match failure {
            Some(failure) if checks.is_empty() => Err(failure),
            Some(_) | None => Ok(checks),
        }
    }

    async fn read_whole(
        &self,
        reading: &PurchaseReading,
        criteria: &Criteria,
        listing: &Listing,
        now: OffsetDateTime,
    ) -> Result<Check, CheckFinalistsError> {
        let number = listing.number();
        let Some(dossier) = reading.dossier(number) else {
            return Err(CheckerError::new("nothing is known of it").into());
        };
        let text = Findings::new(self.broker).text(listing.place()).await?;
        let text = format!("{}\n\n{text}", listing.title());

        let finalist = Finalist {
            title: listing.title(),
            text: &text,
            dossier,
            criteria,
        };
        let checked = self.checker.check(&finalist).await?.quoting(&text);

        Ok(Check::new(
            listing.task(),
            number,
            listing.place(),
            checked,
            now,
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    use async_trait::async_trait;
    use counterparty::placing::ids::ClientId;
    use counterparty::placing::port::Connection;
    use counterparty::placing::testing::FakeBroker;
    use shopper_domain::buying::check::{Checked, Correction};
    use shopper_domain::buying::condition::{Condition, Test};
    use shopper_domain::buying::criteria::{Comparison, Concern, Limit, Scale, Score, Wish};
    use shopper_domain::buying::offer::{Currency, Offer};
    use shopper_domain::buying::omission::Omission;
    use shopper_domain::buying::purchase::Purchase;
    use shopper_domain::buying::value::{Number, Value, Variable};
    use shopper_domain::listing::{FindingPlace, ItemId};
    use shopper_domain::notice::NewNotice;
    use shopper_domain::search::{CounterpartyId, OrderId};
    use shopper_domain::session::SessionId;
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;
    use crate::purchases::critic::{CriticError, Decision};
    use crate::testing::FakeErrands;

    // finds every sofa whose title says so torn
    struct Sceptic {
        read: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl Checker for Sceptic {
        async fn check(&self, finalist: &Finalist<'_>) -> Result<Checked, CheckerError> {
            self.read.lock().unwrap().push(finalist.title.to_owned());
            let torn = Correction::new(Variable::new("torn"), Value::Flag(true), "torn");

            Ok(Checked::new(vec![torn], Vec::new()))
        }
    }

    // asks after the cat, and after a dog nobody spoke of
    #[async_trait]
    impl Critic for Sceptic {
        async fn read(&self, _decision: &Decision<'_>) -> Result<Vec<Omission>, CriticError> {
            let tears = Variable::new("tears_easily");

            Ok(vec![
                Omission::new("my cat can’t tear", tears, "It would be torn in a week"),
                Omission::new("the dog", Variable::new("washable"), "It would smell"),
            ])
        }
    }

    #[tokio::test]
    async fn finalists_are_read_until_those_that_lead_or_would_by_their_sellers_word_have_been() {
        let store = FakeErrands::new();
        let task = TaskId::new(Uuid::from_u128(1));
        let connection = Connection::new(
            "http://broker.test/".parse().unwrap(),
            ClientId::new("shopper".to_owned()),
        );
        let broker = FakeBroker::new(connection, Vec::new());
        let now = datetime!(2026-01-01 10:00 UTC);

        let scale = Scale::Even {
            nothing: Number::new(0.0),
            full: Number::new(100.0),
        };
        let not_torn = Condition::new(Variable::new("torn"), Test::NoneOf(vec![Value::Flag(true)]));
        let criteria = Criteria::new(
            Currency::new("AED"),
            vec![Limit::new(not_torn, "to be sat on")],
            vec![
                Wish::new(
                    Concern::Fit,
                    Variable::new("softness"),
                    60,
                    scale.clone(),
                    "to nap on",
                ),
                Wish::new(
                    Concern::Past,
                    Variable::new("clean"),
                    40,
                    scale,
                    "to live with",
                ),
            ],
            Comparison::default(),
            Vec::new(),
            Number::new(1.0),
            Score::new(70),
        );
        let mut batch = Batch::new();
        let session = SessionId::task(task.uuid());
        let brief = "A soft sofa that my cat can't tear";
        batch.write(Write::Notice(NewNotice::new(session, brief, true, now)));
        batch.write(Write::NewPurchase(
            Purchase::new(task).decided_by(criteria.unwrap()),
        ));

        // the ten softest are torn, and those after them are not; the last is soft and doesn't say how clean it is
        for number in 1..=40_u32 {
            let shop = CounterpartyId::new("big-shop");
            let place = FindingPlace::new(OrderId::new(Uuid::from_u128(2)), u64::from(number));
            let title = match number {
                1..=10 => format!("Sofa {number}, torn"),
                _ => format!("Sofa {number}"),
            };
            let softness = match number {
                40 => 95,
                _ => 100 - number,
            };
            let mut attributes = BTreeMap::new();
            attributes.insert(Variable::new("softness"), Value::number(softness.into()));
            if number < 40 {
                attributes.insert(Variable::new("clean"), Value::number(100.0));
            }
            let listing = Listing::new(
                task,
                ListingNumber::new(number),
                ItemId::found(&shop, None, place),
                shop,
                place,
                &title,
                None,
            );
            batch.write(Write::Listing(
                listing.with_offer(Offer::new(None, attributes)),
            ));
        }
        store.commit(&batch).await.unwrap();

        let sceptic = Sceptic {
            read: Mutex::new(Vec::new()),
        };
        let sessions = SessionTables::new(&store, &store, &store, &store);
        let check = CheckFinalists::new(
            store.tables(),
            sessions,
            &broker,
            &sceptic,
            &sceptic,
            &store,
        );
        check.run(task, now).await.unwrap();
        check.run(task, now).await.unwrap();

        let reading = ReadPurchase::new(store.tables()).run(task).await.unwrap();
        let ranking = reading.ranking().unwrap();
        let unread = ranking.places().iter().filter(|place| !place.is_checked());
        let unread = unread.map(|place| place.listing().value());
        assert_eq!(sceptic.read.lock().unwrap().len(), 31);
        assert_eq!(ranking.excluded().len(), 10);
        assert_eq!(unread.collect::<Vec<_>>(), (31..=39).collect::<Vec<_>>());

        let omissions = reading.purchase().open_omissions();
        let omissions = omissions.iter().map(|omission| omission.variable().as_str());
        assert_eq!(omissions.collect::<Vec<_>>(), ["tears_easily"]);
    }
}
