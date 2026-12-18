use std::sync::Arc;

use counterparty::placing::counterparties::{Counterparty, CounterpartyState};
use counterparty::placing::findings::{Envelope, FindingPosted, StoredFile};
use counterparty::placing::ids::{ClientId, FileName, LogId, OrderId, Seq};
use counterparty::placing::log::{Cursor, EventKind, EventPage, LoggedEvent};
use time::macros::datetime;
use ui::FollowedLog;
use uuid::uuid;

use crate::harness::{Message, listen};

#[tokio::test]
async fn a_live_page_gets_each_new_finding_its_filter_admits_or_hears_that_it_missed_some() {
    let red_bicycle = FindingPosted::new(
        OrderId::new(uuid!("11111111-1111-1111-1111-111111111111")),
        1,
        ClientId::new("jane".to_string()),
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
            "sha256 of photo.jpg".to_string(),
            None,
        )],
    );
    let blue_kettle = FindingPosted::new(
        OrderId::new(uuid!("11111111-1111-1111-1111-111111111111")),
        2,
        ClientId::new("joe".to_string()),
        None,
        Envelope::new(
            datetime!(2026-01-01 11:00 UTC),
            "Blue kettle".to_string(),
            None,
            None,
        ),
        vec![],
    );
    let at = datetime!(2026-01-01 12:00 UTC);
    let log = Arc::new(FollowedLog::new(1000));
    log.start(Cursor::new(Seq::new(10), LogId::new("big-log".to_string())));
    log.append(EventPage::new(
        vec![
            LoggedEvent::new(Seq::new(11), at, EventKind::FindingPosted(red_bicycle)),
            LoggedEvent::new(
                Seq::new(12),
                at,
                EventKind::CounterpartyUnregistered(Counterparty::new(
                    ClientId::new("jane".to_string()),
                    "Counterparty one".to_string(),
                    None,
                    datetime!(2026-01-01 09:00 UTC),
                    CounterpartyState::Unregistered,
                )),
            ),
            LoggedEvent::new(Seq::new(13), at, EventKind::FindingPosted(blue_kettle)),
        ],
        Cursor::new(Seq::new(13), LogId::new("big-log".to_string())),
    ));

    let fresh = listen(
        log.clone(),
        "/live/findings?counterparty=jane&since=10&log=big-log",
        None,
    )
    .await;
    let reconnected = listen(
        log.clone(),
        "/live/findings?since=10&log=big-log",
        Some("12"),
    )
    .await;
    let stale = listen(
        log.clone(),
        "/live/findings?since=10&log=big-log",
        Some("5"),
    )
    .await;
    let other_log = listen(log, "/live/findings?since=12&log=old-log", None).await;

    assert_eq!(
        fresh,
        [
            Message {
                event: "item".to_string(),
                id: "11".to_string(),
                text: [
                    "Red bicycle",
                    "2026-01-01 10:00:00 UTC",
                    "Counterparty",
                    "jane",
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
        [("item", "13", Some("Blue kettle".to_string()))]
    );
    assert_eq!(
        stale,
        [Message {
            event: "missed".to_string(),
            id: String::new(),
            text: vec![],
        }]
    );
    assert_eq!(other_log, stale);
}
