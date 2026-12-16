use std::time::Duration;

use operator::Operator;
use shopper_actions::judgments::judge_next::{JudgeNext, JudgeNextError, Judged};
use shopper_domain::judgment::{Ruling, Verdict};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::alarm::Alarm;
use crate::error::Error;

// how long an item the judge can't read waits before it is tried again
const RETRYING: Duration = Duration::from_secs(60);

// judges the items that wait, one at a time, so each is read knowing every one that fit before it; what fits is shown
// at once
pub async fn judge(
    judge_next: &JudgeNext<'_>,
    operator: Option<&dyn Operator>,
    to_judge: &Notify,
    to_show: &Notify,
    stopping: &CancellationToken,
) -> Result<(), Error> {
    let mut alarm = Alarm::new(operator);

    loop {
        // an item whose reading is cut off by a stop waits for the next start
        let judged = tokio::select! {
            judged = judge_next.run() => judged,
            _ = stopping.cancelled() => return Ok(()),
        };

        match judged {
            Ok(Judged::Judged(judgment)) => {
                alarm.clear();
                let ruling = match judgment.verdict().map(Verdict::opinion) {
                    Some(opinion) => match opinion.ruling() {
                        Ruling::Fits => "fits",
                        Ruling::Misses => "misses",
                        Ruling::Repeats(_) => "repeats",
                    },
                    None => "none",
                };
                info!(request = %judgment.request(), item = %judgment.item(), ruling, "an item is judged");
                to_show.notify_one();
                continue;
            }
            Ok(Judged::ChangedMeanwhile) => {
                info!("an item or its request changed while it was judged, and it is read again");
                continue;
            }
            Ok(Judged::PassedOver { judgment, why }) => {
                warn!(request = %judgment.request(), item = %judgment.item(), %why, "an item is passed over until it is found again");
                continue;
            }
            Ok(Judged::Nothing) => {}
            Err(JudgeNextError::Store(error)) => {
                stopping.cancel();
                return Err(error.into());
            }
            Err(error @ (JudgeNextError::Broker(_) | JudgeNextError::Judge(_))) => {
                warn!(%error, "an item waits to be judged until the next try");
                let trouble =
                    format!("The shopper can't judge what was found, and keeps trying: {error}");
                alarm.raise(&trouble).await;
            }
        }

        tokio::select! {
            _ = to_judge.notified() => {}
            _ = tokio::time::sleep(RETRYING) => {}
            _ = stopping.cancelled() => return Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use futures_util::FutureExt;
    use operator::testing::FakeOperator;
    use seeker::ids::{ClientId, OrderId};
    use seeker::port::Connection;
    use seeker::testing::{FakeBroker, FakeFinding};
    use shopper_actions::findings::Findings;
    use shopper_actions::judge::JudgeError;
    use shopper_actions::repositories::{JudgmentRepository, RequestRepository};
    use shopper_actions::testing::{FakeJudge, FakeJudgments, FakeRequests};
    use shopper_domain::judgment::{Judgment, Opinion};
    use shopper_domain::message::MessageNumber;
    use shopper_domain::people::TelegramId;
    use shopper_domain::request::{Request, Terms, TurnId};
    use shopper_domain::sighting::{FindingPlace, ItemId, Sighting, TextDigest};
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn an_item_waits_out_a_judge_that_is_away_with_the_operator_told_once_then_wakes_the_cards()
     {
        let john = TelegramId::new(100);
        let turn = TurnId::new(TelegramId::new(1), john, MessageNumber::new(8));
        let sofa = Request::new(turn.request(1), john, Terms::new(r#"{"want":"sofa"}"#), "");
        let broker_url = "http://broker.test/".parse().unwrap();
        let shopper = ClientId::new("shopper".to_owned());
        let broker = FakeBroker::new(Connection::new(broker_url, shopper), Vec::new());
        let requests = FakeRequests::new();
        let judgments = FakeJudgments::new();
        requests.add(&sofa).await.unwrap();

        let order = Uuid::from_u128(1);
        let grey_sofa = FakeFinding::new("big-shop", OrderId::new(order), 1, "Grey sofa")
            .with_file("record.json", "record", "500 AED");
        broker.post(&grey_sofa).await;

        let place = FindingPlace::new(order, 1);
        let seen_at = datetime!(2026-01-05 10:00 UTC);
        let text = TextDigest::new("500 AED");
        let item = ItemId::unreferenced(place);
        let sighting = Sighting::new(item, place, seen_at, "Grey sofa", None, text);
        judgments.add(&Judgment::new(sofa.id(), sighting)).await.unwrap();

        let away = || JudgeError::Unavailable {
            reason: "the model is away".to_owned(),
        };
        let fits = Opinion::new(Ruling::Fits, "Grey, as you asked", None, "3 seats");
        let model = FakeJudge::new(vec![Err(away()), Err(away()), Ok(fits)]);
        let judge_next = JudgeNext::new(&requests, &judgments, Findings::new(&broker), &model);
        let operator = FakeOperator::default();
        let to_judge = Notify::new();
        let to_show = Notify::new();
        let stopping = CancellationToken::new();
        let judging = judge(&judge_next, Some(&operator), &to_judge, &to_show, &stopping);

        let cards = async {
            let mut woken = Vec::new();
            for _ in 0..3 {
                tokio::time::sleep(Duration::from_secs(50)).await;
                woken.push(to_show.notified().now_or_never().is_some());
            }
            stopping.cancel();

            woken
        };
        let (judged, woken) = tokio::join!(judging, cards);

        assert!(judged.is_ok());
        assert_eq!(woken, [false, false, true]);
        assert_eq!(
            *operator.told.lock().await,
            [
                "The shopper can't judge what was found, and keeps trying: the judge can't be asked: the model is away"
            ]
        );
    }
}
