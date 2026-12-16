use std::time::Duration;

use operator::Operator;
use shopper_actions::cards::show_next::{ShowNext, ShowNextError, Shown};
use shopper_actions::chat::ChatError;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::alarm::Alarm;
use crate::error::Error;

// how long a card the bot can't send waits before it is tried again
const RETRYING: Duration = Duration::from_secs(60);
// Telegram takes about a message a second in one chat
const BETWEEN_CARDS: Duration = Duration::from_secs(1);

// sends the cards that are due, one at a time; a stop waits for the card under way, which would be sent twice if it
// were cut off before it is kept
pub async fn show(
    show_next: &ShowNext<'_>,
    operator: Option<&dyn Operator>,
    to_show: &Notify,
    stopping: &CancellationToken,
) -> Result<(), Error> {
    let mut alarm = Alarm::new(operator);

    while !stopping.is_cancelled() {
        let pause = match show_next.run().await {
            Ok(Shown::Card(card)) => {
                alarm.clear();
                info!(request = %card.request(), item = %card.item(), "an item is shown");
                BETWEEN_CARDS
            }
            Ok(Shown::LetGo { why }) => {
                info!(%why, "an item that was due is not shown");
                continue;
            }
            Ok(Shown::Nothing) => {
                tokio::select! {
                    _ = to_show.notified() => {}
                    _ = tokio::time::sleep(RETRYING) => {}
                    _ = stopping.cancelled() => {}
                }
                continue;
            }
            Err(ShowNextError::Store(error)) => {
                stopping.cancel();
                return Err(error.into());
            }
            Err(ShowNextError::Chat(ChatError::Flooded { wait, .. })) => {
                warn!(?wait, "Telegram asks the bot to wait with its cards");
                wait
            }
            Err(
                error @ (ShowNextError::Broker(_)
                | ShowNextError::Chat(
                    ChatError::Unavailable { .. } | ChatError::Refused { .. },
                )),
            ) => {
                warn!(%error, "an item waits to be shown until the next try");
                let trouble =
                    format!("The shopper can't show what fits, and keeps trying: {error}");
                alarm.raise(&trouble).await;
                RETRYING
            }
        };

        // more to show doesn't hurry a pause
        tokio::select! {
            _ = tokio::time::sleep(pause) => {}
            _ = stopping.cancelled() => {}
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use operator::testing::FakeOperator;
    use seeker::ids::ClientId;
    use seeker::port::Connection;
    use seeker::testing::FakeBroker;
    use shopper_actions::findings::Findings;
    use shopper_actions::repositories::{JudgmentRepository, RequestRepository};
    use shopper_actions::testing::{FakeCards, FakeChat, FakeJudgments, FakeRequests};
    use shopper_domain::judgment::{Judgment, Opinion, Ruling};
    use shopper_domain::message::MessageNumber;
    use shopper_domain::people::TelegramId;
    use shopper_domain::request::{Request, Terms, TurnId};
    use shopper_domain::sighting::{FindingPlace, ItemId, Sighting, TextDigest};
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn cards_go_out_a_second_apart_wait_as_long_as_telegram_asks_and_a_minute_when_it_is_away()
     {
        let john = TelegramId::new(100);
        let turn = TurnId::new(TelegramId::new(1), john, MessageNumber::new(8));
        let sofa = Request::new(turn.request(1), john, Terms::new(r#"{"want":"sofa"}"#), "");
        let broker_url = "http://broker.test/".parse().unwrap();
        let shopper = ClientId::new("shopper".to_owned());
        let broker = FakeBroker::new(Connection::new(broker_url, shopper), Vec::new());
        let requests = FakeRequests::new();
        let judgments = FakeJudgments::new();
        let cards = FakeCards::new();
        let chat = FakeChat::new();
        requests.add(&sofa).await.unwrap();

        for n in 1..=3 {
            let place = FindingPlace::new(Uuid::from_u128(1), n);
            let sighting = Sighting::new(
                ItemId::unreferenced(place),
                place,
                datetime!(2026-01-05 10:00 UTC) + time::Duration::minutes(n as i64),
                &format!("Sofa {n}"),
                None,
                TextDigest::new("500 AED"),
            );
            let fits = Opinion::new(Ruling::Fits, "Grey, as you asked", None, "3 seats");
            let judgment = Judgment::new(sofa.id(), sighting).judged(fits, 1);
            judgments.add(&judgment).await.unwrap();
        }

        // the first waits out Telegram being away, then being flooded, and the others follow
        let away = ChatError::Unavailable {
            doing: "show an item".to_owned(),
            reason: "Telegram is away".to_owned(),
        };
        let flooded = ChatError::Flooded {
            doing: "show an item".to_owned(),
            wait: Duration::from_secs(7),
        };
        chat.fail_next(away).await;
        chat.fail_next(flooded).await;

        let show_next = ShowNext::new(&requests, &judgments, &cards, Findings::new(&broker), &chat);
        let operator = FakeOperator::default();
        let to_show = Notify::new();
        let stopping = CancellationToken::new();
        let showing = show(&show_next, Some(&operator), &to_show, &stopping);

        let watching = async {
            let mut sent = Vec::new();
            for millis in [66_500, 1000, 1000, 1000] {
                tokio::time::sleep(Duration::from_millis(millis)).await;
                sent.push(chat.done().await.len());
            }
            stopping.cancel();

            sent
        };
        let (shown, sent) = tokio::join!(showing, watching);

        assert!(shown.is_ok());
        assert_eq!(sent, [0, 1, 2, 3]);
        assert_eq!(
            *operator.told.lock().await,
            [
                "The shopper can't show what fits, and keeps trying: the bot can't show an item: Telegram is away"
            ]
        );
    }
}
