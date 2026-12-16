use seeker::ids::{OrderId, ScheduleId};
use seeker::orders::{Content, InvalidContent};
use seeker::port::{Broker, BrokerError};
use seeker::schedules::ScheduleTerms;
use shopper_domain::people::TelegramId;
use shopper_domain::request::{LatestChange, Request, RequestId, RequestState, Terms};

use crate::repositories::{PutError, RequestRepository, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum SendRequestError {
    #[error("the request's terms can't be an order's content, which {0}")]
    Terms(#[from] InvalidContent),
    #[error(transparent)]
    Broker(#[from] BrokerError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sent {
    Taken(Request),
    // its person changed it while it was sent, so the broker is owed that change
    ChangedMeanwhile,
    NothingOwed,
}

// how often the broker runs every request, and how long each of its orders is active
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cadence {
    cron: String,
    active_for: String,
}

impl Cadence {
    pub fn new(cron: &str, active_for: &str) -> Self {
        Self {
            cron: cron.to_owned(),
            active_for: active_for.to_owned(),
        }
    }

    pub fn schedule_terms(&self, terms: &Terms) -> Result<ScheduleTerms, InvalidContent> {
        let template = Content::typed(terms.json().to_owned())?;

        Ok(ScheduleTerms::new(
            template,
            self.cron.clone(),
            self.active_for.clone(),
        ))
    }
}

// brings the broker in line with a request; every call changes nothing when made twice, so one cut off is made again
pub struct SendRequest<'a> {
    requests: &'a dyn RequestRepository,
    broker: &'a dyn Broker,
    cadence: &'a Cadence,
}

impl<'a> SendRequest<'a> {
    pub fn new(
        requests: &'a dyn RequestRepository,
        broker: &'a dyn Broker,
        cadence: &'a Cadence,
    ) -> Self {
        Self {
            requests,
            broker,
            cadence,
        }
    }

    pub async fn run(&self, person: TelegramId, id: RequestId) -> Result<Sent, SendRequestError> {
        // read just before it is sent: while others were, its person may have ended it
        let Some(request) = self.requests.find(person, id).await? else {
            return Ok(Sent::NothingOwed);
        };
        if request.latest_change() == LatestChange::Taken {
            return Ok(Sent::NothingOwed);
        }

        let schedule = ScheduleId::new(id.uuid());
        match request.state() {
            RequestState::Searching => {
                let terms = self.cadence.schedule_terms(request.terms())?;
                self.broker.save_schedule(schedule, &terms).await?;
                self.broker.resume_schedule(schedule).await?;
                self.broker.run_schedule(schedule, OrderId::new(request.run_order())).await?;
            }
            RequestState::Paused => {
                let terms = self.cadence.schedule_terms(request.terms())?;
                self.broker.save_schedule(schedule, &terms).await?;
                self.broker.pause_schedule(schedule).await?;
            }
            RequestState::Ended => match self.broker.end_schedule(schedule).await {
                Ok(()) => {}
                // one that ended before the broker ever had it has nothing to end
                Err(error) if error.is_refused_as("not_found") => {}
                Err(error) => return Err(error.into()),
            },
        }

        let taken = request.taken();
        match self.requests.put(&taken).await {
            Ok(()) => Ok(Sent::Taken(taken)),
            Err(PutError::Outdated(_)) => Ok(Sent::ChangedMeanwhile),
            Err(PutError::Store(error)) => Err(error.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use seeker::ids::ClientId;
    use seeker::port::Connection;
    use seeker::testing::FakeBroker;
    use shopper_domain::message::MessageNumber;
    use shopper_domain::request::{Change, TurnId};

    use super::*;
    use crate::requests::change_request::ChangeRequest;
    use crate::testing::FakeRequests;

    #[tokio::test]
    async fn each_change_is_sent_whole_and_a_run_whose_answer_was_lost_is_never_run_twice() {
        let john = TelegramId::new(100);
        let turn = TurnId::new(TelegramId::new(1), john, MessageNumber::new(8));
        let sofa = Request::new(turn.request(1), john, Terms::new(r#"{"want":"sofa"}"#), "");
        let broker_url = "http://broker.test/".parse().unwrap();
        let shopper = ClientId::new("shopper".to_owned());
        let broker = FakeBroker::new(Connection::new(broker_url, shopper), Vec::new());
        let requests = FakeRequests::new();
        let cadence = Cadence::new("0 6 * * *", "P2D");
        let send = SendRequest::new(&requests, &broker, &cadence);
        let change = ChangeRequest::new(&requests);

        requests.add(&sofa).await.unwrap();
        broker.lose_answer_to("run").await;
        let cut_off = send.run(john, sofa.id()).await;
        let sent_again = send.run(john, sofa.id()).await;
        let once_taken = send.run(john, sofa.id()).await.unwrap();

        let grey = Change::Revise {
            terms: Some(Terms::new(r#"{"want":"grey sofa"}"#)),
            notes: None,
        };
        for change_made in [&grey, &Change::Pause, &Change::Resume, &Change::End] {
            change.run(john, sofa.id(), change_made).await.unwrap();
            send.run(john, sofa.id()).await.unwrap();
        }

        assert_eq!(
            cut_off.unwrap_err().to_string(),
            "the broker at http://broker.test/ can't be reached: the answer to run was lost"
        );
        assert!(matches!(sent_again, Ok(Sent::Taken(_))));
        assert_eq!(once_taken, Sent::NothingOwed);
        assert_eq!(
            broker.asked().await,
            [
                r#"save "0 6 * * *" for P2D: {"want":"sofa"}"#,
                "resume",
                "run",
                r#"save "0 6 * * *" for P2D: {"want":"sofa"}"#,
                "resume",
                "run",
                r#"save "0 6 * * *" for P2D: {"want":"grey sofa"}"#,
                "resume",
                "run",
                r#"save "0 6 * * *" for P2D: {"want":"grey sofa"}"#,
                "pause",
                r#"save "0 6 * * *" for P2D: {"want":"grey sofa"}"#,
                "resume",
                "run",
                "end",
            ]
        );
        assert_eq!(
            broker
                .published()
                .await
                .iter()
                .map(|order| format!("{} {}", order.content().text(), order.state().name()))
                .collect::<Vec<_>>(),
            [
                r#"{"want":"sofa"} cancelled"#,
                r#"{"want":"grey sofa"} cancelled"#,
                r#"{"want":"grey sofa"} active"#,
            ]
        );
    }

    #[tokio::test]
    async fn a_request_is_sent_as_it_is_now_and_one_changed_while_it_is_sent_stays_owed() {
        let john = TelegramId::new(100);
        let turn = TurnId::new(TelegramId::new(1), john, MessageNumber::new(8));
        let sofa = Request::new(turn.request(1), john, Terms::new(r#"{"want":"sofa"}"#), "");
        let bike = Request::new(turn.request(2), john, Terms::new(r#"{"want":"bike"}"#), "");
        let broker_url = "http://broker.test/".parse().unwrap();
        let shopper = ClientId::new("shopper".to_owned());
        let broker = FakeBroker::new(Connection::new(broker_url, shopper), Vec::new());
        let requests = FakeRequests::new();
        let cadence = Cadence::new("0 6 * * *", "P2D");
        let send = SendRequest::new(&requests, &broker, &cadence);

        // ended before the broker ever had it: nothing is published, and there is nothing to end
        requests.add(&sofa).await.unwrap();
        ChangeRequest::new(&requests).run(john, sofa.id(), &Change::End).await.unwrap();
        let never_sent = send.run(john, sofa.id()).await.unwrap();

        requests.add(&bike).await.unwrap();
        requests.move_before_next_put().await;
        let outrun = send.run(john, bike.id()).await.unwrap();
        let still_owed = requests.owed().await.unwrap();

        assert!(matches!(never_sent, Sent::Taken(_)));
        assert_eq!(outrun, Sent::ChangedMeanwhile);
        assert_eq!(still_owed, [bike.with_version(2)]);
        assert_eq!(
            broker.asked().await,
            [
                "end",
                r#"save "0 6 * * *" for P2D: {"want":"bike"}"#,
                "resume",
                "run"
            ]
        );
    }
}
