use std::sync::Arc;

use axum::http::StatusCode;
use counterparty::placing::ids::{ClientId, LogId, OrderId, ScheduleId, Seq};
use counterparty::placing::log::{Cursor, EventKind, EventPage, LoggedEvent};
use counterparty::placing::orders::{Answer, OrderState};
use counterparty::placing::schedules::ScheduleState;
use time::macros::datetime;
use ui::FollowedLog;
use uuid::uuid;

use crate::harness::{FakeBroker, Message, get, get_before_following, listen};

#[tokio::test]
async fn shows_the_logs_latest_events_newest_at_the_bottom_and_tails_those_of_a_type() {
    let red_bicycle = OrderId::new(uuid!("11111111-1111-1111-1111-111111111111"));
    let counterparty = |name: &str| ClientId::new(name.to_string());
    let kinds = [
        EventKind::OrderPublished {
            order: red_bicycle,
            owner: counterparty("ui"),
            audience: 2,
        },
        EventKind::OfferAnswered {
            order: red_bicycle,
            counterparty: counterparty("joe"),
            answer: Answer::No,
            reason: Some("Only sells cars".to_string()),
        },
        EventKind::SlotsReserved {
            order: red_bicycle,
            counterparty: counterparty("jane"),
            numbers: vec![1, 2],
        },
        EventKind::OrderEnded {
            order: red_bicycle,
            state: OrderState::Cancelled,
        },
        EventKind::ScheduleChanged {
            schedule: ScheduleId::new(uuid!("44444444-4444-4444-4444-444444444444")),
            state: ScheduleState::Running,
        },
    ];
    let events: Vec<LoggedEvent> = kinds
        .into_iter()
        .zip(1..)
        .map(|(kind, seq)| LoggedEvent::new(Seq::new(seq), datetime!(2026-01-01 10:00 UTC), kind))
        .collect();
    let broker = Arc::new(FakeBroker::with_log(events.clone()));

    let latest = get(broker.clone(), "/log").await;
    let latest_as_upto_0 = get(broker.clone(), "/log?upto=0").await;
    let ended_up_to_4 = get(broker.clone(), "/log?type=order.ended&upto=4").await;
    let before_following = get_before_following(broker.clone(), "/log").await;
    let refused = get(broker.clone(), "/log?type=order.moved").await;

    let followed = Arc::new(FollowedLog::new(1000));
    followed.start(Cursor::new(Seq::new(0), LogId::new("big-log".to_string())));
    followed.append(EventPage::new(
        events,
        Cursor::new(Seq::new(5), LogId::new("big-log".to_string())),
    ));
    let tailed = listen(
        followed,
        "/live/log?type=order.ended&since=2&log=big-log",
        None,
    )
    .await;

    assert_eq!(latest.status, StatusCode::OK);
    assert_eq!(
        latest.main(),
        [
            "Log",
            "Events 1–5 of 5, newest at the bottom",
            "Type",
            "any",
            "counterparty.registered",
            "counterparty.unregistered",
            "order.published",
            "offer.answered",
            "offer.looked",
            "order.ended",
            "slots.reserved",
            "finding.posted",
            "slot.released",
            "schedule.changed",
            "Filter",
            "This page missed a stretch of the log.",
            "Reload",
            "Seq",
            "Written",
            "Type",
            "What",
            "1",
            "2026-01-01 10:00:00 UTC",
            "order.published",
            "ui",
            "published",
            "11111111",
            ", offered to 2 counterparties",
            "2",
            "2026-01-01 10:00:00 UTC",
            "offer.answered",
            "joe",
            "answered",
            "no",
            "to",
            "11111111",
            ": Only sells cars",
            "3",
            "2026-01-01 10:00:00 UTC",
            "slots.reserved",
            "jane",
            "reserved slots 1, 2 of",
            "11111111",
            "4",
            "2026-01-01 10:00:00 UTC",
            "order.ended",
            "11111111",
            "cancelled",
            "5",
            "2026-01-01 10:00:00 UTC",
            "schedule.changed",
            "schedule",
            "44444444-4444-4444-4444-444444444444",
            "running",
        ]
    );
    assert_eq!(
        latest.links(),
        [
            "/log",
            "/orders?owner=ui",
            "/orders/11111111-1111-1111-1111-111111111111",
            "/?counterparty=joe",
            "/orders/11111111-1111-1111-1111-111111111111",
            "/?counterparty=jane",
            "/orders/11111111-1111-1111-1111-111111111111",
            "/orders/11111111-1111-1111-1111-111111111111",
            "/schedules/44444444-4444-4444-4444-444444444444",
        ]
    );
    assert_eq!(
        latest.live().as_deref(),
        Some("/live/log?since=5&log=big-log")
    );
    assert_eq!(latest_as_upto_0.main(), latest.main());
    assert_eq!(
        (before_following.main(), before_following.live()),
        (latest.main(), None)
    );

    assert_eq!(
        ended_up_to_4.main(),
        [
            "Log",
            "Events 1–4 of 5, newest at the bottom; 1 of them",
            "order.ended",
            "Type",
            "any",
            "counterparty.registered",
            "counterparty.unregistered",
            "order.published",
            "offer.answered",
            "offer.looked",
            "order.ended",
            "slots.reserved",
            "finding.posted",
            "slot.released",
            "schedule.changed",
            "Filter",
            "Clear",
            "Seq",
            "Written",
            "Type",
            "What",
            "4",
            "2026-01-01 10:00:00 UTC",
            "order.ended",
            "11111111",
            "cancelled",
            "Latest ↓",
        ]
    );
    assert_eq!(ended_up_to_4.pager(), ["/log?type=order.ended"]);
    assert_eq!(ended_up_to_4.live(), None);
    assert_eq!(
        (refused.status, refused.main()[1].as_str()),
        (
            StatusCode::BAD_REQUEST,
            r#"Type: "order.moved" isn't a type of event the log holds"#
        )
    );

    assert_eq!(
        tailed,
        [
            Message {
                event: "item".to_string(),
                id: "4".to_string(),
                text: [
                    "4",
                    "2026-01-01 10:00:00 UTC",
                    "order.ended",
                    "11111111",
                    "cancelled"
                ]
                .map(str::to_string)
                .to_vec(),
            },
            Message {
                event: "seen".to_string(),
                id: "5".to_string(),
                text: vec![],
            },
        ]
    );
    assert_eq!(
        broker.asked(),
        [
            "log end",
            "events after 0 up to 5",
            "events after 2 up to 5",
            "events after 4 up to 5",
            "log end",
            "events after 0 up to 5",
            "events after 2 up to 5",
            "events after 4 up to 5",
            "log end",
            "events after 0 up to 4",
            "events after 2 up to 4",
            "log end",
            "events after 0 up to 5",
            "events after 2 up to 5",
            "events after 4 up to 5",
        ]
    );
}
