use seeker::port::BrokerError;
use shopper_domain::card::Card;
use shopper_domain::request::Request;
use tracing::warn;

use crate::chat::{Chat, ChatError};
use crate::findings::Findings;
use crate::repositories::{
    CardRepository, JudgmentRepository, PutError, RequestRepository, StoreError,
};

#[derive(Debug, thiserror::Error)]
pub enum ShowNextError {
    #[error(transparent)]
    Broker(#[from] BrokerError),
    #[error(transparent)]
    Chat(#[from] ChatError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shown {
    Nothing,
    Card(Card),
    // the chat refuses it for good, so nobody is sent it
    LetGo { why: String },
}

// shows the person the next item a card is due for, of those on a request that is searching; a card is sent before it
// is kept, so a stop between the two may send it twice but never loses it
pub struct ShowNext<'a> {
    requests: &'a dyn RequestRepository,
    judgments: &'a dyn JudgmentRepository,
    cards: &'a dyn CardRepository,
    findings: Findings<'a>,
    chat: &'a dyn Chat,
}

impl<'a> ShowNext<'a> {
    pub fn new(
        requests: &'a dyn RequestRepository,
        judgments: &'a dyn JudgmentRepository,
        cards: &'a dyn CardRepository,
        findings: Findings<'a>,
        chat: &'a dyn Chat,
    ) -> Self {
        Self {
            requests,
            judgments,
            cards,
            findings,
            chat,
        }
    }

    pub async fn run(&self) -> Result<Shown, ShowNextError> {
        let searching = self.requests.searching().await?;
        let searching_ids = searching.iter().map(Request::id).collect::<Vec<_>>();

        let Some(mut judgment) = self.judgments.next_to_show(&searching_ids).await? else {
            return Ok(Shown::Nothing);
        };
        let Some(request) = searching.iter().find(|request| request.id() == judgment.request())
        else {
            unreachable!("only the requests asked about have their items shown");
        };
        let (Some(verdict), Some(face)) = (judgment.verdict().cloned(), judgment.face()) else {
            unreachable!("a card is due only for an item that was judged");
        };

        let photo = match self.findings.first_photo(judgment.sighting().place()).await {
            Ok(photo) => photo,
            Err(error) if error.is_outage() => return Err(error.into()),
            Err(error) => {
                warn!(item = %judgment.item(), %error, "an item is shown without its photo, which can't be read");
                None
            }
        };

        let mut sent = self.chat.show(request.person(), &face, photo.as_ref()).await;
        if let (Err(error @ ChatError::Refused { .. }), Some(_)) = (&sent, &photo) {
            warn!(item = %judgment.item(), %error, "an item is shown without its photo, which the chat refused");
            sent = self.chat.show(request.person(), &face, None).await;
        }

        let number = match sent {
            Ok(number) => number,
            Err(error @ ChatError::Refused { .. }) => {
                return match self.judgments.put(&judgment.without_card()).await {
                    Ok(()) | Err(PutError::Outdated(_)) => Ok(Shown::LetGo {
                        why: error.to_string(),
                    }),
                    Err(PutError::Store(error)) => Err(error.into()),
                };
            }
            Err(error @ (ChatError::Unavailable { .. } | ChatError::Flooded { .. })) => {
                return Err(error.into());
            }
        };

        let card = Card::new(
            request.person(),
            number,
            request.id(),
            judgment.item(),
            face,
        );
        self.cards.add(&card).await?;

        // pressed, judged or seen again since it was read, the judgment is shown as it is now
        loop {
            match self.judgments.put(&judgment.shown(&verdict)).await {
                Ok(()) => return Ok(Shown::Card(card)),
                Err(PutError::Outdated(_)) => {}
                Err(PutError::Store(error)) => return Err(error.into()),
            }

            let Some(now) = self.judgments.find(card.request(), card.item()).await? else {
                return Ok(Shown::Card(card));
            };
            judgment = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use seeker::ids::{ClientId, OrderId};
    use seeker::port::Connection;
    use seeker::testing::{FakeBroker, FakeFinding};
    use shopper_domain::judgment::{Judgment, Mark, Opinion, Ruling};
    use shopper_domain::message::MessageNumber;
    use shopper_domain::people::TelegramId;
    use shopper_domain::request::{Change, Request, Terms, TurnId};
    use shopper_domain::sighting::{FindingPlace, ItemId, Sighting, TextDigest};
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;
    use crate::cards::press_card::{PressCard, Pressed};
    use crate::chat::PressId;
    use crate::requests::change_request::ChangeRequest;
    use crate::testing::{FakeCards, FakeChat, FakeJudgments, FakeRequests};

    #[tokio::test]
    async fn an_item_that_fits_is_shown_once_then_for_a_change_until_it_is_disliked() {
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
        let show_next = ShowNext::new(&requests, &judgments, &cards, Findings::new(&broker), &chat);
        let press_card = PressCard::new(&cards, &judgments, &chat);
        requests.add(&sofa).await.unwrap();

        // three sofas that fit, the first with a photo Telegram refuses, the last refused altogether
        let order = Uuid::from_u128(1);
        for n in 1..=3 {
            let finding =
                FakeFinding::new("big-shop", OrderId::new(order), n, &format!("Sofa {n}"))
                    .with_file("photo-1.jpg", "photo", "a photo");
            broker.post(&finding).await;

            let place = FindingPlace::new(order, n);
            let seen_at = datetime!(2026-01-05 10:00 UTC) + time::Duration::minutes(n as i64);
            let sighting = Sighting::new(
                ItemId::unreferenced(place),
                place,
                seen_at,
                &format!("Sofa {n}"),
                None,
                TextDigest::new("500 AED"),
            );
            let fits = Opinion::new(Ruling::Fits, "Grey, as you asked", None, "3 seats");
            let judgment = Judgment::new(sofa.id(), sighting).judged(fits, 1);
            judgments.add(&judgment).await.unwrap();
        }

        let refused = || ChatError::Refused {
            doing: "show an item".to_owned(),
            reason: "no such photo".to_owned(),
        };
        let away = ChatError::Unavailable {
            doing: "show an item".to_owned(),
            reason: "Telegram is away".to_owned(),
        };
        chat.fail_next(away).await;
        let unsent = show_next.run().await.map_err(|error| error.to_string());
        chat.fail_next(refused()).await;
        let first = show_next.run().await.unwrap();
        show_next.run().await.unwrap();
        chat.fail_next(refused()).await;
        chat.fail_next(refused()).await;
        let third = show_next.run().await.unwrap();
        let none_left = show_next.run().await.unwrap();

        // the first gets cheaper and is shown again, then it is disliked, twice, so a newer price is nothing to its person
        let Shown::Card(first) = first else {
            panic!("the first sofa is shown");
        };
        let cheaper = |change| Opinion::new(Ruling::Fits, "Still grey", Some(change), "3 seats");
        let now = judgments.find(sofa.id(), first.item()).await.unwrap().unwrap();
        judgments.put(&now.judged(cheaper("Down to 400 AED"), 1)).await.unwrap();
        show_next.run().await.unwrap();

        let press = PressId::new("press 1");
        let mut pressed = Vec::new();
        for number in [first.number(), first.number(), MessageNumber::new(900)] {
            pressed.push(press_card.run(&press, john, number, Mark::Disliked).await.unwrap());
        }
        let now = judgments.find(sofa.id(), first.item()).await.unwrap().unwrap();
        judgments.put(&now.judged(cheaper("Down to 300 AED"), 1)).await.unwrap();
        let disliked = show_next.run().await.unwrap();

        assert_eq!(
            unsent,
            Err("the bot can't show an item: Telegram is away".to_owned())
        );
        assert_eq!(
            [third, none_left, disliked],
            [
                Shown::LetGo {
                    why: "the chat refuses to let the bot show an item: no such photo".to_owned(),
                },
                Shown::Nothing,
                Shown::Nothing,
            ]
        );
        assert_eq!(
            pressed,
            [
                Pressed::Marked(Mark::Disliked),
                Pressed::Marked(Mark::Disliked),
                Pressed::UnknownCard,
            ]
        );
        assert_eq!(
            chat.done().await,
            [
                "card to 100: Sofa 1 / Grey, as you asked / no photo",
                "card to 100: Sofa 2 / Grey, as you asked / photo-1.jpg",
                "card to 100: Down to 400 AED / Sofa 1 / Still grey / photo-1.jpg",
                "press 1: Noted. I won't show it again.",
                "card 501 is Disliked",
                "press 1: Noted. I won't show it again.",
                "card 501 is Disliked",
                "press 1: I no longer know this card.",
            ]
        );
    }

    #[tokio::test]
    async fn a_card_pressed_while_it_is_kept_stays_shown_and_none_is_sent_while_its_request_is_paused_or_ended()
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
        let show_next = ShowNext::new(&requests, &judgments, &cards, Findings::new(&broker), &chat);
        requests.add(&sofa).await.unwrap();

        // their findings are gone from the broker, so their cards have no photo
        for n in 1..=3 {
            let place = FindingPlace::new(Uuid::from_u128(1), n);
            let seen_at = datetime!(2026-01-05 10:00 UTC) + time::Duration::minutes(n as i64);
            let sighting = Sighting::new(
                ItemId::unreferenced(place),
                place,
                seen_at,
                &format!("Sofa {n}"),
                None,
                TextDigest::new("500 AED"),
            );
            let fits = Opinion::new(Ruling::Fits, "Grey, as you asked", None, "3 seats");
            let judgment = Judgment::new(sofa.id(), sighting).judged(fits, 1);
            judgments.add(&judgment).await.unwrap();
        }

        let first = judgments.all().await.remove(0);
        judgments.put_before_next(first.clone().marked(Mark::Liked)).await;
        show_next.run().await.unwrap();

        // the second waits out the pause, and the third is never sent
        let change_request = ChangeRequest::new(&requests);
        change_request.run(john, sofa.id(), &Change::Pause).await.unwrap();
        let paused = show_next.run().await.unwrap();
        change_request.run(john, sofa.id(), &Change::Resume).await.unwrap();
        show_next.run().await.unwrap();
        change_request.run(john, sofa.id(), &Change::End).await.unwrap();
        let ended = show_next.run().await.unwrap();

        let verdict = first.verdict().unwrap().clone();
        assert_eq!(
            judgments.all().await[0],
            first.marked(Mark::Liked).shown(&verdict).with_version(3)
        );
        assert_eq!([paused, ended], [Shown::Nothing, Shown::Nothing]);
        assert_eq!(
            chat.done().await,
            [
                "card to 100: Sofa 1 / Grey, as you asked / no photo",
                "card to 100: Sofa 2 / Grey, as you asked / no photo",
            ]
        );
    }
}
