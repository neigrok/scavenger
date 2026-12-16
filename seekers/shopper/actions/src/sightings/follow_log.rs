use seeker::ids::Seq;
use seeker::log::Cursor;
use seeker::port::{Broker, BrokerError};
use tracing::warn;

use crate::repositories::{CursorRepository, StoreError};
use crate::requests::owe_again::OweAgain;
use crate::sightings::take_sighting::{TakeSighting, Taken};

#[derive(Debug, thiserror::Error)]
pub enum FollowLogError {
    #[error(transparent)]
    Broker(#[from] BrokerError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Followed {
    // how many findings were on the shopper's requests, and how many of them wait for the judge
    Read { found: usize, to_judge: usize },
    // the broker has another log, so a new database: every request is owed to it again
    AnotherLog { requests: usize },
}

// reads the next page of the broker's log, waiting there for one, and takes its findings as sightings
pub struct FollowLog<'a> {
    broker: &'a dyn Broker,
    cursor: &'a dyn CursorRepository,
    owe_again: OweAgain<'a>,
    take_sighting: TakeSighting<'a>,
}

impl<'a> FollowLog<'a> {
    // how many events are read at once
    const PAGE: usize = 500;

    pub fn new(
        broker: &'a dyn Broker,
        cursor: &'a dyn CursorRepository,
        owe_again: OweAgain<'a>,
        take_sighting: TakeSighting<'a>,
    ) -> Self {
        Self {
            broker,
            cursor,
            owe_again,
            take_sighting,
        }
    }

    pub async fn run(&self) -> Result<Followed, FollowLogError> {
        // a log is read from its start the first time: what was found before the shopper followed it counts too
        let cursor = match self.cursor.find().await? {
            Some(cursor) => cursor,
            None => {
                let end = self.broker.log_end().await?;
                Cursor::new(Seq::new(0), end.log_id().clone())
            }
        };

        let page = match self.broker.events(&cursor, Self::PAGE).await {
            Ok(page) => page,
            Err(BrokerError::CursorUnknown { log_id, .. }) => {
                let requests = self.owe_again.run().await?;
                self.cursor.put(&Cursor::new(Seq::new(0), log_id)).await?;

                return Ok(Followed::AnotherLog { requests });
            }
            Err(error) => return Err(error.into()),
        };

        let (events, cursor) = page.into_parts();
        let mut found = 0;
        let mut to_judge = 0;
        for event in &events {
            let posted = match event.kind() {
                Ok(kind) => kind.finding_posted(),
                Err(unreadable) => {
                    warn!(
                        seq = event.seq().value(),
                        event = unreadable.name(),
                        reason = unreadable.reason(),
                        "the shopper passed over an event it can't read"
                    );
                    None
                }
            };
            let Some(posted) = posted else {
                continue;
            };

            let finding = posted.finding(event.seq());
            match self.take_sighting.run(&finding, posted.series(), event.at()).await? {
                Taken::ToJudge => {
                    found += 1;
                    to_judge += 1;
                }
                Taken::KnownAlready => found += 1,
                Taken::PassedOver => {}
            }
        }

        // the cursor moves last: a page cut off halfway is read again, and what it held before changes nothing
        self.cursor.put(&cursor).await?;

        Ok(Followed::Read { found, to_judge })
    }
}

#[cfg(test)]
mod tests {
    use seeker::ids::{ClientId, OrderId, ScheduleId};
    use seeker::port::Connection;
    use seeker::testing::{FakeBroker, FakeFinding};
    use shopper_domain::judgment::{Judgment, Opinion, Ruling};
    use shopper_domain::message::MessageNumber;
    use shopper_domain::people::TelegramId;
    use shopper_domain::request::{Change, Request, Terms, TurnId};
    use shopper_domain::sighting::ItemId;
    use uuid::Uuid;

    use super::*;
    use crate::repositories::{JudgmentRepository, RequestRepository};
    use crate::requests::change_request::ChangeRequest;
    use crate::requests::send_request::{Cadence, SendRequest};
    use crate::testing::{FakeCursor, FakeJudgments, FakeRequests};

    fn told(judgments: &[Judgment]) -> Vec<String> {
        judgments
            .iter()
            .map(|judgment| {
                let sighting = judgment.sighting();
                format!(
                    "{} in slot {}, {:?}",
                    sighting.title(),
                    sighting.place().slot(),
                    judgment.reading()
                )
            })
            .collect()
    }

    #[tokio::test(start_paused = true)]
    async fn a_listing_found_on_three_runs_is_one_item_and_a_page_read_again_changes_nothing() {
        let john = TelegramId::new(100);
        let turn = TurnId::new(TelegramId::new(1), john, MessageNumber::new(8));
        let sofa = Request::new(turn.request(1), john, Terms::new(r#"{"want":"sofa"}"#), "");
        let bike = Request::new(turn.request(2), john, Terms::new(r#"{"want":"bike"}"#), "");
        let broker_url = "http://broker.test/".parse().unwrap();
        let shopper = ClientId::new("shopper".to_owned());
        let broker = FakeBroker::new(Connection::new(broker_url, shopper), Vec::new());
        let requests = FakeRequests::new();
        let judgments = FakeJudgments::new();
        let cursor = FakeCursor::new();
        let follow = FollowLog::new(
            &broker,
            &cursor,
            OweAgain::new(&requests),
            TakeSighting::new(&requests, &judgments),
        );

        requests.add(&sofa).await.unwrap();
        requests.add(&bike).await.unwrap();
        ChangeRequest::new(&requests).run(john, bike.id(), &Change::End).await.unwrap();

        // two of the sofa's runs, with a post that has no ref, an ended request's bike and someone else's lamp
        let run = |n: u128| OrderId::new(Uuid::from_u128(n));
        let sofas = ScheduleId::new(sofa.id().uuid());
        let grey = |order, n, text| {
            FakeFinding::new("big-shop", order, n, "Grey sofa")
                .with_series(sofas)
                .with_reference("sofa-1")
                .with_file("record.json", "record", text)
                .with_file("photo-1.jpg", "photo", "a photo")
        };
        broker.post(&grey(run(1), 1, "500 AED")).await;
        let post = FakeFinding::new("chats", run(1), 2, "A sofa, barely used").with_series(sofas);
        broker.post(&post).await;
        let red_bike = FakeFinding::new("big-shop", run(5), 1, "Red bike");
        broker.post(&red_bike.clone().with_series(ScheduleId::new(bike.id().uuid()))).await;
        broker.post(&red_bike).await;
        let monday = follow.run().await.unwrap();

        let first = judgments.find(sofa.id(), ItemId::referenced("big-shop", "sofa-1")).await;
        let fits = Opinion::new(Ruling::Fits, "Grey, as you asked", None, "3 seats");
        judgments.put(&first.unwrap().unwrap().judged(fits, 1)).await.unwrap();
        broker.post(&grey(run(2), 1, "500 AED")).await;
        let tuesday = follow.run().await.unwrap();
        let after_tuesday = judgments.all().await;

        broker.post(&grey(run(3), 1, "400 AED")).await;
        let wednesday = follow.run().await.unwrap();
        let after_wednesday = judgments.all().await;

        cursor
            .put(&Cursor::new(
                Seq::new(0),
                broker.log_end().await.unwrap().log_id().clone(),
            ))
            .await
            .unwrap();
        follow.run().await.unwrap();

        assert_eq!(
            [monday, tuesday, wednesday],
            [
                Followed::Read {
                    found: 2,
                    to_judge: 2
                },
                Followed::Read {
                    found: 1,
                    to_judge: 0
                },
                Followed::Read {
                    found: 1,
                    to_judge: 1
                },
            ]
        );
        assert_eq!(
            told(&after_tuesday),
            [
                "Grey sofa in slot 1, Done",
                "A sofa, barely used in slot 2, Waiting"
            ]
        );
        assert_eq!(
            told(&after_wednesday),
            [
                "Grey sofa in slot 1, Waiting",
                "A sofa, barely used in slot 2, Waiting"
            ]
        );
        assert_eq!(judgments.all().await, after_wednesday);
    }

    #[tokio::test(start_paused = true)]
    async fn a_broker_with_a_new_database_is_sent_every_request_again_under_orders_it_never_had() {
        let john = TelegramId::new(100);
        let turn = TurnId::new(TelegramId::new(1), john, MessageNumber::new(8));
        let sofa = Request::new(turn.request(1), john, Terms::new(r#"{"want":"sofa"}"#), "");
        let broker_url = "http://broker.test/".parse().unwrap();
        let shopper = ClientId::new("shopper".to_owned());
        let broker = FakeBroker::new(Connection::new(broker_url, shopper), Vec::new());
        let requests = FakeRequests::new();
        let judgments = FakeJudgments::new();
        let cursor = FakeCursor::new();
        let cadence = Cadence::new("0 6 * * *", "P2D");
        let send = SendRequest::new(&requests, &broker, &cadence);
        let follow = FollowLog::new(
            &broker,
            &cursor,
            OweAgain::new(&requests),
            TakeSighting::new(&requests, &judgments),
        );

        requests.add(&sofa).await.unwrap();
        send.run(john, sofa.id()).await.unwrap();
        follow.run().await.unwrap();
        let before = broker.published().await[0].id();

        broker.lose_database().await;
        let lost = follow.run().await.unwrap();
        send.run(john, sofa.id()).await.unwrap();
        let orders = broker.published().await;

        // a sofa found in the new database, in the slot the first one had in the old
        let found = FakeFinding::new("big-shop", orders[0].id(), 1, "Grey sofa")
            .with_series(ScheduleId::new(sofa.id().uuid()));
        broker.post(&found).await;
        let read = follow.run().await.unwrap();

        assert_eq!(lost, Followed::AnotherLog { requests: 1 });
        assert_eq!(orders.len(), 1);
        assert_ne!(orders[0].id(), before);
        assert_eq!(
            read,
            Followed::Read {
                found: 1,
                to_judge: 1
            }
        );
    }
}
