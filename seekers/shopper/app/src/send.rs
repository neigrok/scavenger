use std::time::Duration;

use operator::Operator;
use shopper_actions::repositories::RequestRepository;
use shopper_actions::requests::send_request::{SendRequest, SendRequestError, Sent};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::alarm::Alarm;
use crate::error::Error;

// how long a change the broker didn't take waits before it is sent again
const RETRYING: Duration = Duration::from_secs(60);

// sends the broker every change to a request it is owed, again until it takes it; told after each turn that there
// may be one
pub async fn send(
    requests: &dyn RequestRepository,
    send_request: &SendRequest<'_>,
    operator: Option<&dyn Operator>,
    requests_changed: &Notify,
    stopping: &CancellationToken,
) -> Result<(), Error> {
    let mut alarm = Alarm::new(operator);

    loop {
        let owed = match requests.owed().await {
            Ok(owed) => owed,
            Err(error) => {
                stopping.cancel();
                return Err(error.into());
            }
        };

        let mut untaken = None;
        for request in owed {
            // a stop lets the request under way finish, and the rest are sent at the next start
            if stopping.is_cancelled() {
                return Ok(());
            }

            let id = request.id();
            match send_request.run(request.person(), id).await {
                Ok(Sent::Taken(request)) => {
                    info!(request = %id, state = ?request.state(), run = request.runs(), "the broker has a request's latest change");
                }
                Ok(Sent::ChangedMeanwhile) => {
                    info!(request = %id, "a request changed while it was sent")
                }
                Ok(Sent::NothingOwed) => {}
                Err(SendRequestError::Store(error)) => {
                    stopping.cancel();
                    return Err(error.into());
                }
                Err(error @ (SendRequestError::Terms(_) | SendRequestError::Broker(_))) => {
                    warn!(request = %id, %error, "a request's latest change waits for the next try");
                    untaken = Some(error);
                }
            }
        }

        match untaken {
            Some(error) => {
                let trouble = format!(
                    "The shopper can't send its searches to the broker, and keeps trying: {error}"
                );
                alarm.raise(&trouble).await;
            }
            None => alarm.clear(),
        }

        tokio::select! {
            _ = requests_changed.notified() => {}
            _ = tokio::time::sleep(RETRYING) => {}
            _ = stopping.cancelled() => return Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use operator::testing::FakeOperator;
    use seeker::ids::ClientId;
    use seeker::port::Connection;
    use seeker::testing::FakeBroker;
    use shopper_actions::requests::send_request::Cadence;
    use shopper_actions::testing::FakeRequests;
    use shopper_domain::message::MessageNumber;
    use shopper_domain::people::TelegramId;
    use shopper_domain::request::{Request, Terms, TurnId};

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_change_goes_out_when_told_and_again_each_minute_until_taken_with_the_operator_told_once()
     {
        let john = TelegramId::new(100);
        let turn = TurnId::new(TelegramId::new(1), john, MessageNumber::new(8));
        let sofa = Request::new(turn.request(1), john, Terms::new(r#"{"want":"sofa"}"#), "");
        let broker_url = "http://broker.test/".parse().unwrap();
        let shopper = ClientId::new("shopper".to_owned());
        let broker = FakeBroker::new(Connection::new(broker_url, shopper), Vec::new());
        let requests = FakeRequests::new();
        let cadence = Cadence::new("0 6 * * *", "P2D");
        let send_request = SendRequest::new(&requests, &broker, &cadence);
        let operator = FakeOperator::default();
        let requests_changed = Notify::new();
        let stopping = CancellationToken::new();
        let sending = send(
            &requests,
            &send_request,
            Some(&operator),
            &requests_changed,
            &stopping,
        );

        let turns = async {
            // the loop is waiting by the time the turn starts its request
            tokio::time::sleep(Duration::from_secs(1)).await;
            broker.lose_answer_to("run").await;
            broker.lose_answer_to("run").await;
            requests.add(&sofa).await.unwrap();
            requests_changed.notify_one();

            let mut runs = Vec::new();
            for seconds in [1, 30, 30, 60, 60] {
                tokio::time::sleep(Duration::from_secs(seconds)).await;
                let asked = broker.asked().await;
                runs.push(asked.iter().filter(|call| *call == "run").count());
            }
            stopping.cancel();

            runs
        };
        let (sent, runs) = tokio::join!(sending, turns);

        assert!(sent.is_ok());
        assert_eq!(runs, [1, 1, 2, 3, 3]);
        assert_eq!(broker.published().await.len(), 1);
        assert_eq!(requests.owed().await.unwrap(), []);
        assert_eq!(
            *operator.told.lock().await,
            [
                "The shopper can't send its searches to the broker, and keeps trying: the broker at \
              http://broker.test/ can't be reached: the answer to run was lost"
            ]
        );
    }
}
