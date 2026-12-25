#![allow(clippy::unwrap_used)]

mod telegram;

use std::sync::Arc;
use std::time::Duration;

use coordinator::api::{Coordinator, router};
use coordinator::listen::listen;
use coordinator::shoppers::{Shopper, Shoppers};
use coordinator::store::Store;
use coordinator::telegram::Telegram;
use serde_json::{Value, json};
use telegram_bot::bot::Bot;
use telegram_bot::ids::{ChatId, MessageId, UpdateId};
use telegram_bot::messages::{Text, Upload};
use telegram_bot::pages::{Block, Page};
use telegram_bot::updates::Event;
use tokio::net::TcpListener;

use crate::telegram::FakeTelegram;

fn wait() -> Duration {
    Duration::from_millis(1500)
}

// the numbers of the messages it is given, or of those whose buttons were pressed, confirming all before
async fn heard(bot: &Bot, last: &mut Option<UpdateId>) -> Vec<i64> {
    let updates = bot.updates_after(*last, wait()).await.unwrap();
    *last = updates.last().map(|update| update.id()).or(*last);

    let numbers = updates.iter().map(|update| match update.event() {
        Event::Message(message) => message.id().value(),
        Event::Press(press) => press.message().value(),
        Event::Added(_) | Event::Other | Event::Unreadable { .. } => unreachable!("not sent here"),
    });
    numbers.collect()
}

fn written(update: i64, number: i64, reply_to: Option<i64>) -> Value {
    let chat = json!({"id": 100, "type": "private", "first_name": "John"});
    let mut message = json!({"message_id": number, "chat": chat, "text": "Hello"});
    if let Some(replied) = reply_to {
        message["reply_to_message"] = json!({"message_id": replied, "chat": chat});
    }

    json!({"update_id": update, "message": message})
}

fn pressed(update: i64, number: i64) -> Value {
    let chat = json!({"id": 100, "type": "private", "first_name": "John"});
    let john = json!({"id": 100, "first_name": "John"});
    let message = json!({"message_id": number, "chat": chat});

    json!({"update_id": update, "callback_query": {"id": "press", "from": john, "message": message, "data": "stop"}})
}

#[tokio::test]
async fn a_message_goes_to_all_shoppers_and_a_reply_or_a_press_only_to_the_one_it_answers() {
    let folder = tempfile::tempdir().unwrap();
    let telegram = FakeTelegram::start().await;
    let shoppers = vec![Shopper::new("a", "1:first"), Shopper::new("b", "1:second")];
    let coordinator = Arc::new(Coordinator {
        shoppers: Shoppers::new(shoppers).unwrap(),
        store: Store::open(&folder.path().join("coordinator.db")).await.unwrap(),
        telegram: Telegram::new(telegram.address(), "1:real"),
    });
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let serving = router(Arc::clone(&coordinator));
    tokio::spawn(async move { axum::serve(listener, serving).await.unwrap() });
    tokio::spawn(async move {
        listen(
            &coordinator.telegram,
            &coordinator.store,
            &coordinator.shoppers,
        )
        .await;
    });
    let a = Bot::new("1:first").with_api(&address);
    let b = Bot::new("1:second").with_api(&address);
    let john = ChatId::new(100);
    let mut last_a = None;
    let mut last_b = None;

    // a plain message, which both answer: b with a photo, which goes as a form
    telegram.happen(written(1, 10, None)).await;
    let first = [heard(&a, &mut last_a).await, heard(&b, &mut last_b).await];
    let page = Page::new()
        .with_block(Block::Photo(Upload::new(
            "sofa.jpg",
            "image/jpeg",
            vec![1, 2],
        )))
        .with_block(Block::Heading("Big sofa".to_owned()));
    let from_a = a.send_text(john, &Text::new("Looking")).await.unwrap();
    let from_b = b.send_page(john, &page).await.unwrap();
    a.react(john, MessageId::new(10), "👍").await.unwrap();

    // a reply to each, a press under b's, a reply to what was itself said to b, and a plain message again
    telegram.happen(written(2, 20, Some(from_a.value()))).await;
    telegram.happen(written(3, 21, Some(from_b.value()))).await;
    telegram.happen(pressed(4, from_b.value())).await;
    telegram.happen(written(5, 22, Some(21))).await;
    telegram.happen(written(6, 23, None)).await;
    let mut then_a = Vec::new();
    let mut then_b = Vec::new();
    while !then_a.contains(&23) {
        then_a.extend(heard(&a, &mut last_a).await);
    }
    while !then_b.contains(&23) {
        then_b.extend(heard(&b, &mut last_b).await);
    }

    let stranger = Bot::new("1:third").with_api(&address);
    let stranger = stranger.send_text(john, &Text::new("Hello")).await;
    assert_eq!(first, [[10], [10]]);
    assert_eq!(then_a, [20, 23]);
    assert_eq!(then_b, [21, from_b.value(), 22, 23]);
    assert_eq!(
        telegram.said().await,
        ["(a) Looking", "(b) Big sofa + 2 bytes", "(a) 👍"]
    );
    assert!(stranger.is_err());
}

#[tokio::test]
async fn a_shopper_alone_speaks_without_a_mark() {
    let folder = tempfile::tempdir().unwrap();
    let telegram = FakeTelegram::start().await;
    let coordinator = Arc::new(Coordinator {
        shoppers: Shoppers::new(vec![Shopper::new("a", "1:first")]).unwrap(),
        store: Store::open(&folder.path().join("coordinator.db")).await.unwrap(),
        telegram: Telegram::new(telegram.address(), "1:real"),
    });
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router(coordinator)).await.unwrap() });
    let alone = Bot::new("1:first").with_api(&address);

    alone.send_text(ChatId::new(100), &Text::new("Looking")).await.unwrap();

    assert_eq!(telegram.said().await, ["Looking"]);
}
