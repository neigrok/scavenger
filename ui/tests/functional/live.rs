use std::sync::Arc;

use time::macros::datetime;
use tokio_util::sync::CancellationToken;
use ui::{
    ClientId, Cursor, Envelope, EventKind, EventPage, FileName, FindingPosted, FollowedLog, LogId,
    LoggedEvent, OrderId, Seq, StoredFile,
};
use uuid::uuid;

use crate::harness::{Message, listen};

#[tokio::test]
async fn a_live_page_gets_each_new_finding_its_filter_admits_or_hears_that_it_missed_some() {
    let red_bicycle = FindingPosted::new(
        OrderId::new(uuid!("11111111-1111-1111-1111-111111111111")),
        1,
        ClientId::new("finder-one".to_string()),
        None,
        Envelope::new(
            datetime!(2026-01-01 10:00 UTC),
            "Red bicycle".to_string(),
            None,
            None,
        ),
        vec![StoredFile::new(
            FileName::new("photo.jpg".to_string()).unwrap(),
            "image/jpeg".to_string(),
            2048,
        )],
    );
    let blue_kettle = FindingPosted::new(
        OrderId::new(uuid!("11111111-1111-1111-1111-111111111111")),
        2,
        ClientId::new("finder-two".to_string()),
        None,
        Envelope::new(
            datetime!(2026-01-01 11:00 UTC),
            "Blue kettle".to_string(),
            None,
            None,
        ),
        vec![],
    );
    let log = Arc::new(FollowedLog::new(1000, CancellationToken::new()));
    log.start(Seq::new(10));
    log.append(EventPage::new(
        vec![
            LoggedEvent::new(Seq::new(11), EventKind::FindingPosted(red_bicycle)),
            LoggedEvent::new(
                Seq::new(12),
                EventKind::Other("order.published".to_string()),
            ),
            LoggedEvent::new(Seq::new(13), EventKind::FindingPosted(blue_kettle)),
        ],
        Cursor::new(Seq::new(13), Some(LogId::new("big-log".to_string()))),
    ));
    log.stopping().cancel();

    let fresh = listen(
        log.clone(),
        "/live/findings?finder=finder-one&since=10",
        None,
    )
    .await;
    let reconnected = listen(log.clone(), "/live/findings?since=10", Some("12")).await;
    let stale = listen(log, "/live/findings?since=10", Some("5")).await;

    assert_eq!(
        fresh,
        [
            Message {
                event: "finding".to_string(),
                id: "11".to_string(),
                text: [
                    "Red bicycle",
                    "2026-01-01 10:00:00 UTC",
                    "Finder",
                    "finder-one",
                    "Order",
                    "11111111",
                    "· slot 1",
                ]
                .map(str::to_string)
                .to_vec(),
            },
            Message {
                event: "seen".to_string(),
                id: "13".to_string(),
                text: vec![],
            },
        ]
    );
    let reconnected: Vec<_> = reconnected
        .iter()
        .map(|message| {
            (
                message.event.as_str(),
                message.id.as_str(),
                message.text.first().cloned(),
            )
        })
        .collect();
    assert_eq!(
        reconnected,
        [("finding", "13", Some("Blue kettle".to_string()))]
    );
    assert_eq!(
        stale,
        [Message {
            event: "missed".to_string(),
            id: String::new(),
            text: vec![],
        }]
    );
}
