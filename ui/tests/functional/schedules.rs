use std::sync::Arc;

use axum::http::StatusCode;
use time::macros::datetime;
use ui::{
    ClientId, Content, OrderEnd, OrderId, Schedule, ScheduleId, SchedulePhase, ScheduleTerms,
};
use uuid::uuid;

use crate::harness::{FakeBroker, OrderOf, get};

#[tokio::test]
async fn lists_schedules_and_shows_one_with_its_current_order_and_its_orders() {
    let weekly_kettle = Schedule::new(
        ScheduleId::new(uuid!("44444444-4444-4444-4444-444444444444")),
        ClientId::new("ui-seeker".to_string()),
        ScheduleTerms::new(
            Content::typed(r#"{"want": "Blue kettle"}"#.to_string()).unwrap(),
            "0 9 * * mon".to_string(),
            "P7D".to_string(),
        ),
        SchedulePhase::Running {
            next_fire_at: datetime!(2026-01-12 09:00 UTC),
        },
        Some(OrderId::new(uuid!("22222222-2222-2222-2222-222222222222"))),
        Some("Original failure".to_string()),
    );
    let paused_bicycle = Schedule::new(
        ScheduleId::new(uuid!("55555555-5555-5555-5555-555555555555")),
        ClientId::new("manual-seeker".to_string()),
        ScheduleTerms::new(
            Content::typed(r#"{"want":"Red bicycle"}"#.to_string()).unwrap(),
            "*/10 * * * *".to_string(),
            "PT10M".to_string(),
        ),
        SchedulePhase::Paused,
        None,
        None,
    );

    let first_kettle = OrderOf {
        id: uuid!("11111111-1111-1111-1111-111111111111"),
        seeker: "ui-seeker",
        series: Some(uuid!("44444444-4444-4444-4444-444444444444")),
        published_at: datetime!(2026-01-05 09:00 UTC),
        active_until: datetime!(2026-01-12 09:00 UTC),
        content: r#"{"want": "Blue kettle"}"#,
        end: Some(OrderEnd::Cancelled {
            at: datetime!(2026-01-12 09:00 UTC),
        }),
    };
    let second_kettle = OrderOf {
        id: uuid!("22222222-2222-2222-2222-222222222222"),
        seeker: "ui-seeker",
        series: Some(uuid!("44444444-4444-4444-4444-444444444444")),
        published_at: datetime!(2026-01-12 09:00 UTC),
        active_until: datetime!(2026-01-19 09:00 UTC),
        content: r#"{"want": "Blue kettle"}"#,
        end: None,
    };
    let broker = Arc::new(FakeBroker::with_schedules(
        vec![weekly_kettle, paused_bicycle],
        vec![first_kettle.build(), second_kettle.build()],
    ));

    let listed = get(broker.clone(), "/schedules").await;
    let refused = get(broker.clone(), "/schedules?state=lost").await;
    let shown = get(
        broker.clone(),
        "/schedules/44444444-4444-4444-4444-444444444444",
    )
    .await;

    assert_eq!(listed.status, StatusCode::OK);
    assert_eq!(
        listed.main(),
        [
            "Schedules",
            "1–2 of 2, newest first",
            "State",
            "any",
            "running",
            "paused",
            "ended",
            "Seeker",
            "Filter",
            "Schedule",
            "Seeker",
            "State",
            "Cron",
            "Active for",
            "Template",
            "Next run",
            "55555555",
            "manual-seeker",
            "paused",
            "*/10 * * * *",
            "PT10M",
            r#"{"want":"Red bicycle"}"#,
            "none while paused",
            "44444444",
            "ui-seeker",
            "running",
            "failing",
            "0 9 * * mon",
            "P7D",
            r#"{"want": "Blue kettle"}"#,
            "2026-01-12 09:00:00 UTC",
        ]
    );
    assert_eq!(
        listed.links(),
        [
            "/schedules/55555555-5555-5555-5555-555555555555",
            "/schedules?seeker=manual-seeker",
            "/schedules/44444444-4444-4444-4444-444444444444",
            "/schedules?seeker=ui-seeker",
        ]
    );
    assert_eq!(
        (refused.status, refused.main()[1].as_str()),
        (
            StatusCode::BAD_REQUEST,
            r#"State: "lost" isn't running, paused or ended"#
        )
    );

    assert_eq!(shown.status, StatusCode::OK);
    assert_eq!(
        shown.main(),
        [
            "Schedule 44444444",
            "running",
            "Id",
            "44444444-4444-4444-4444-444444444444",
            "Seeker",
            "ui-seeker",
            "Cron",
            "0 9 * * mon",
            "UTC",
            "Active for",
            "P7D",
            "Next run",
            "2026-01-12 09:00:00 UTC",
            "Current order",
            "22222222",
            "active",
            "until 2026-01-19 09:00:00 UTC",
            "Last run failed",
            "Original failure",
            "Template",
            r#"{"want": "Blue kettle"}"#,
            "Orders",
            "1–2 of 2, newest first",
            "Published",
            "Order",
            "Seeker",
            "State",
            "Content",
            "Ends",
            "2026-01-12 09:00:00 UTC",
            "22222222",
            "ui-seeker",
            "active",
            r#"{"want": "Blue kettle"}"#,
            "until 2026-01-19 09:00:00 UTC",
            "2026-01-05 09:00:00 UTC",
            "11111111",
            "ui-seeker",
            "cancelled",
            r#"{"want": "Blue kettle"}"#,
            "cancelled 2026-01-12 09:00:00 UTC",
        ]
    );
    assert_eq!(
        shown.links(),
        [
            "/schedules?seeker=ui-seeker",
            "/orders/22222222-2222-2222-2222-222222222222",
            "/orders/22222222-2222-2222-2222-222222222222",
            "/orders?seeker=ui-seeker",
            "/orders/11111111-1111-1111-1111-111111111111",
            "/orders?seeker=ui-seeker",
        ]
    );
    assert_eq!(
        broker.asked(),
        [
            "schedules  offset=0 limit=1",
            "schedules  offset=0 limit=2",
            "schedule 44444444-4444-4444-4444-444444444444",
            "order 22222222-2222-2222-2222-222222222222",
            "orders series=44444444-4444-4444-4444-444444444444 offset=0 limit=1",
            "orders series=44444444-4444-4444-4444-444444444444 offset=0 limit=2",
        ]
    );
}
