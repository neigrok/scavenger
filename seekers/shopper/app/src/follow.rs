use std::time::Duration;

use operator::Operator;
use shopper_actions::sightings::follow_log::{FollowLog, FollowLogError, Followed};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::alarm::Alarm;
use crate::error::Error;

// how long a broker that can't be read is left before it is tried again
const RETRYING: Duration = Duration::from_secs(60);

// follows the broker's log, each read waiting there for news: what was found wakes the judge, and a broker that lost
// its database is sent every request again
pub async fn follow(
    follow_log: &FollowLog<'_>,
    operator: Option<&dyn Operator>,
    to_judge: &Notify,
    requests_changed: &Notify,
    stopping: &CancellationToken,
) -> Result<(), Error> {
    let mut alarm = Alarm::new(operator);

    loop {
        // a read cut off by a stop is read again at the next start, which changes nothing it had taken
        let followed = tokio::select! {
            followed = follow_log.run() => followed,
            _ = stopping.cancelled() => return Ok(()),
        };

        match followed {
            Ok(Followed::Read {
                found,
                to_judge: waiting,
            }) => {
                alarm.clear();
                if found > 0 {
                    info!(found, to_judge = waiting, "findings came in");
                    to_judge.notify_one();
                }
            }
            Ok(Followed::AnotherLog { requests }) => {
                warn!(
                    requests,
                    "the broker has a new database, and is sent every request again"
                );
                requests_changed.notify_one();
            }
            Err(FollowLogError::Store(error)) => {
                stopping.cancel();
                return Err(error.into());
            }
            Err(FollowLogError::Broker(error)) => {
                warn!(%error, "the broker's log can't be read yet");
                let trouble = format!(
                    "The shopper can't read what the finders find, and keeps trying: {error}"
                );
                alarm.raise(&trouble).await;

                tokio::select! {
                    _ = tokio::time::sleep(RETRYING) => {}
                    _ = stopping.cancelled() => return Ok(()),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use futures_util::FutureExt;
    use operator::testing::FakeOperator;
    use seeker::ids::{ClientId, OrderId, ScheduleId};
    use seeker::port::Connection;
    use seeker::testing::{FakeBroker, FakeFinding};
    use shopper_actions::repositories::RequestRepository;
    use shopper_actions::requests::owe_again::OweAgain;
    use shopper_actions::sightings::take_sighting::TakeSighting;
    use shopper_actions::testing::{FakeCursor, FakeJudgments, FakeRequests};
    use shopper_domain::message::MessageNumber;
    use shopper_domain::people::TelegramId;
    use shopper_domain::request::{Request, Terms, TurnId};
    use uuid::Uuid;

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn what_is_found_wakes_the_judge_a_new_database_the_sender_and_a_stop_cuts_the_wait_for_news()
     {
        let john = TelegramId::new(100);
        let turn = TurnId::new(TelegramId::new(1), john, MessageNumber::new(8));
        let sofa = Request::new(turn.request(1), john, Terms::new(r#"{"want":"sofa"}"#), "");
        let broker_url = "http://broker.test/".parse().unwrap();
        let shopper = ClientId::new("shopper".to_owned());
        let broker = FakeBroker::new(Connection::new(broker_url, shopper), Vec::new());
        let requests = FakeRequests::new();
        let judgments = FakeJudgments::new();
        let cursor = FakeCursor::new();
        requests.add(&sofa).await.unwrap();

        let take_sighting = TakeSighting::new(&requests, &judgments);
        let follow_log = FollowLog::new(&broker, &cursor, OweAgain::new(&requests), take_sighting);
        let operator = FakeOperator::default();
        let to_judge = Notify::new();
        let requests_changed = Notify::new();
        let stopping = CancellationToken::new();
        let following = follow(
            &follow_log,
            Some(&operator),
            &to_judge,
            &requests_changed,
            &stopping,
        );

        let woken = || {
            let judge = to_judge.notified().now_or_never().is_some();
            let sender = requests_changed.notified().now_or_never().is_some();

            [judge, sender]
        };
        let finders = async {
            let grey_sofa =
                FakeFinding::new("big-shop", OrderId::new(Uuid::from_u128(1)), 1, "Grey sofa")
                    .with_series(ScheduleId::new(sofa.id().uuid()))
                    .with_file("record.json", "record", "500 AED");
            broker.post(&grey_sofa).await;
            tokio::time::sleep(Duration::from_secs(30)).await;
            let once_found = woken();

            tokio::time::sleep(Duration::from_secs(30)).await;
            let with_no_news = woken();

            broker.lose_database().await;
            tokio::time::sleep(Duration::from_secs(30)).await;
            let once_lost = woken();

            let stopped_at = tokio::time::Instant::now();
            stopping.cancel();

            ([once_found, with_no_news, once_lost], stopped_at)
        };
        let ((followed, ended_at), (woken, stopped_at)) = tokio::join!(
            following.map(|followed| (followed, tokio::time::Instant::now())),
            finders
        );

        assert!(followed.is_ok());
        assert_eq!(woken, [[true, false], [false, false], [false, true]]);
        assert_eq!(ended_at, stopped_at);
        assert_eq!(requests.owed().await.unwrap().len(), 1);
        assert!(operator.told.lock().await.is_empty());
    }
}
