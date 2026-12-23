use shopper_domain::batch::{Batch, Write};
use shopper_domain::buying::purchase::Undecided;
use shopper_domain::buying::seller_answer::{SellerAnswer, SellerAnswerError};
use shopper_domain::listing::ListingNumber;
use shopper_domain::notice::Notice;
use shopper_domain::session::SessionId;
use shopper_domain::task::TaskId;

use crate::purchases::rank_offers::RankOffers;
use crate::purchases::read_purchase::ReadPurchase;
use crate::repositories::{Batches, StoreError};
use crate::sessions::SessionTables;
use crate::tasks::TaskTables;

#[derive(Debug, thiserror::Error)]
pub enum NoteSellerAnswersError {
    #[error("this task has no offer #{number}, only {found} of them")]
    Unknown { number: u32, found: usize },
    #[error(transparent)]
    Answer(#[from] SellerAnswerError),
    #[error(transparent)]
    Undecided(#[from] Undecided),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// keeps what the seller of an offer answered, as its person passed it on, and ranks every offer anew by it
pub struct NoteSellerAnswers<'a> {
    tables: TaskTables<'a>,
    sessions: SessionTables<'a>,
    batches: &'a dyn Batches,
}

impl<'a> NoteSellerAnswers<'a> {
    pub fn new(
        tables: TaskTables<'a>,
        sessions: SessionTables<'a>,
        batches: &'a dyn Batches,
    ) -> Self {
        Self {
            tables,
            sessions,
            batches,
        }
    }

    pub async fn run(
        &self,
        task: TaskId,
        listing: ListingNumber,
        answers: Vec<SellerAnswer>,
    ) -> Result<String, NoteSellerAnswersError> {
        let listings = self.tables.listings.by_task(task).await?;
        if listings.iter().all(|found| found.number() != listing) {
            return Err(NoteSellerAnswersError::Unknown {
                number: listing.value(),
                found: listings.len(),
            });
        }

        let told = self.sessions.notices.told(SessionId::task(task.uuid())).await?;
        let told = told.iter().map(Notice::text).collect::<Vec<_>>().join("\n\n");
        let mut batch = Batch::new();
        for answer in answers {
            batch.write(Write::SellerAnswer(answer.quoted_from(&told)?));
        }
        self.batches
            .commit(&batch)
            .await
            .map_err(|error| StoreError::new("keep a seller's answers", &error.to_string()))?;

        let reading = ReadPurchase::new(self.tables).run(task).await?;
        let ranking = reading.ranking()?;

        Ok(format!(
            "Kept, and it stands over what the ad says. The ranking now:\n{}",
            RankOffers::words(&reading, &ranking, &[listing])?
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use shopper_domain::buying::criteria::{Comparison, Concern, Criteria, Scale, Score, Wish};
    use shopper_domain::buying::offer::{Currency, Offer};
    use shopper_domain::buying::purchase::Purchase;
    use shopper_domain::buying::value::{Number, Value, Variable};
    use shopper_domain::listing::{FindingPlace, ItemId, Listing};
    use shopper_domain::notice::NewNotice;
    use shopper_domain::search::{CounterpartyId, OrderId};
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;
    use crate::testing::FakeErrands;

    #[tokio::test]
    async fn what_a_seller_answered_ranks_their_offer_however_often_it_is_found_again() {
        let store = FakeErrands::new();
        let task = TaskId::new(Uuid::from_u128(1));
        let now = datetime!(2026-01-01 10:00 UTC);
        let wish = |name: &str| {
            let scale = Scale::Even {
                nothing: Number::new(0.0),
                full: Number::new(100.0),
            };

            Wish::new(Concern::Fit, Variable::new(name), 50, scale, "to nap on")
        };
        let criteria = Criteria::new(
            Currency::new("AED"),
            Vec::new(),
            vec![wish("softness"), wish("clean")],
            Comparison::default(),
            Vec::new(),
            Number::new(1.0),
            Score::new(70),
        );
        let sofa = |number: u32, slot: u64, said: &[(&str, f64)]| {
            let shop = CounterpartyId::new("big-shop");
            let place = FindingPlace::new(OrderId::new(Uuid::from_u128(2)), slot);
            let said =
                said.iter().map(|(name, value)| (Variable::new(name), Value::number(*value)));

            Listing::new(
                task,
                ListingNumber::new(number),
                ItemId::found(&shop, Some(&format!("https://shop.test/{number}")), place),
                shop,
                place,
                "Big sofa",
                None,
            )
            .with_offer(Offer::new(None, said.collect::<BTreeMap<_, _>>()))
        };

        let session = SessionId::task(task.uuid());
        let told = "About #2: the seller says it is 90% clean.";
        let mut batch = Batch::new();
        batch.write(Write::Notice(NewNotice::new(session, told, true, now)));
        batch.write(Write::NewPurchase(
            Purchase::new(task).decided_by(criteria.unwrap()),
        ));
        batch.write(Write::Listing(sofa(
            1,
            1,
            &[("softness", 80.0), ("clean", 80.0)],
        )));
        batch.write(Write::Listing(sofa(2, 2, &[("softness", 90.0)])));
        store.commit(&batch).await.unwrap();

        let sessions = SessionTables::new(&store, &store, &store, &store);
        let note = NoteSellerAnswers::new(store.tables(), sessions, &store);
        let answer = |variable: &str, says: &str| {
            let listing = ListingNumber::new(2);
            let value = Value::number(90.0);

            vec![SellerAnswer::new(
                task,
                listing,
                Variable::new(variable),
                value,
                says,
                now,
            )]
        };
        let invented = note.run(task, ListingNumber::new(2), answer("clean", "spotless")).await;
        let worked_out = note.run(task, ListingNumber::new(2), answer("fair_price", "90%")).await;
        note.run(
            task,
            ListingNumber::new(2),
            answer("clean", "it is 90% clean"),
        )
        .await
        .unwrap();

        let mut batch = Batch::new();
        batch.write(Write::Listing(sofa(2, 3, &[("softness", 90.0)])));
        store.commit(&batch).await.unwrap();

        let reading = ReadPurchase::new(store.tables()).run(task).await.unwrap();
        let ranking = reading.ranking().unwrap();
        let places = ranking.places().iter();
        let places = places.map(|place| (place.listing().value(), place.score().value()));
        assert_eq!(places.collect::<Vec<_>>(), [(2, 90), (1, 80)]);

        let refused = [invented, worked_out].map(|refused| refused.unwrap_err().to_string());
        assert_eq!(
            refused,
            [
                "\"spotless\" is not in what their person told you: copy their own words, or ask them what the seller \
                 said",
                "\"fair_price\" is worked out from the rest: no seller answers it",
            ]
        );
    }
}
