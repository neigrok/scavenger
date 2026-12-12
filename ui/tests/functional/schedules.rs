use std::sync::Arc;

use axum::http::StatusCode;
use time::macros::datetime;
use ui::{
    BrokerError, ClientId, Content, OrderEnd, OrderId, Schedule, ScheduleId, SchedulePhase,
    ScheduleTerms,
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
            next_fire_at: datetime!(2026-01-26 09:00 UTC),
        },
        Some(OrderId::new(uuid!("22222222-2222-2222-2222-222222222222"))),
        Some("Original failure".to_string()),
    );
    let ended_bicycle = Schedule::new(
        ScheduleId::new(uuid!("55555555-5555-5555-5555-555555555555")),
        ClientId::new("manual-seeker".to_string()),
        ScheduleTerms::new(
            Content::typed(r#"{"want":"Red bicycle"}"#.to_string()).unwrap(),
            "*/10 * * * *".to_string(),
            "PT10M".to_string(),
        ),
        SchedulePhase::Ended,
        None,
        Some("Original failure".to_string()),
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
        end: Some(OrderEnd::Expired {
            at: datetime!(2026-01-19 09:00 UTC),
        }),
    };
    let broker = Arc::new(FakeBroker::with_schedules(
        vec![weekly_kettle, ended_bicycle.clone()],
        vec![first_kettle.build(), second_kettle.build()],
    ));
    let kettle_page = "/schedules/44444444-4444-4444-4444-444444444444";

    let listed = get(broker.clone(), "/schedules").await;
    let refused = get(broker.clone(), "/schedules?state=lost").await;
    let shown = get(broker.clone(), kettle_page).await;
    broker.fail_next(BrokerError::Unreachable {
        broker: "http://broker.test/".parse().unwrap(),
        reason: "connection refused".to_string(),
    });
    let latest_unread = get(broker.clone(), kettle_page).await;

    let ended_broker = Arc::new(FakeBroker::with_schedules(vec![ended_bicycle], vec![]));
    let ended = get(
        ended_broker,
        "/schedules/55555555-5555-5555-5555-555555555555",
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
            "55555555-5555-5555-5555-555555555555",
            "manual-seeker",
            "ended",
            "*/10 * * * *",
            "PT10M",
            r#"{"want":"Red bicycle"}"#,
            "never",
            "44444444-4444-4444-4444-444444444444",
            "ui-seeker",
            "running",
            "failing",
            "0 9 * * mon",
            "P7D",
            r#"{"want": "Blue kettle"}"#,
            "2026-01-26 09:00:00 UTC",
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
        (refused.status, refused.main()[1].as_str(), refused.header()),
        (
            StatusCode::BAD_REQUEST,
            r#"State: "lost" isn't running, paused or ended"#,
            [
                "Schedules · scavenger",
                "scavenger",
                "Findings",
                "Orders",
                "Schedules",
                "Log"
            ]
            .into_iter()
            .chain(["as", "ui-seeker", "http://broker.test/"])
            .map(str::to_string)
            .collect()
        )
    );

    let kettle = [
        "Schedule 44444444-4444-4444-4444-444444444444",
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
        "2026-01-26 09:00:00 UTC",
        "Latest order",
        "22222222",
    ];
    let kettle_rest = [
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
        "expired",
        r#"{"want": "Blue kettle"}"#,
        "expired 2026-01-19 09:00:00 UTC",
        "2026-01-05 09:00:00 UTC",
        "11111111",
        "ui-seeker",
        "cancelled",
        r#"{"want": "Blue kettle"}"#,
        "cancelled 2026-01-12 09:00:00 UTC",
    ];
    let kettle_page_with = |latest: &[&str]| -> Vec<String> {
        kettle.iter().chain(latest).chain(&kettle_rest).map(|text| text.to_string()).collect()
    };
    assert_eq!(shown.status, StatusCode::OK);
    assert_eq!(
        shown.main(),
        kettle_page_with(&["expired", "at 2026-01-19 09:00:00 UTC"])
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
    assert_eq!(latest_unread.status, StatusCode::OK);
    assert_eq!(
        latest_unread.main(),
        kettle_page_with(&[
            "the broker at http://broker.test/ can't be reached: connection refused"
        ])
    );

    assert_eq!(
        ended.main(),
        [
            "Schedule 55555555-5555-5555-5555-555555555555",
            "ended",
            "Id",
            "55555555-5555-5555-5555-555555555555",
            "Seeker",
            "manual-seeker",
            "Cron",
            "*/10 * * * *",
            "UTC",
            "Active for",
            "PT10M",
            "Next run",
            "never",
            "Latest order",
            "none",
            "Last run failed",
            "Original failure",
            "Template",
            r#"{"want":"Red bicycle"}"#,
            "Orders",
            "No orders.",
        ]
    );

    let reads_of_the_kettle = [
        "schedule 44444444-4444-4444-4444-444444444444",
        "order 22222222-2222-2222-2222-222222222222",
        "orders series=44444444-4444-4444-4444-444444444444 offset=0 limit=1",
        "orders series=44444444-4444-4444-4444-444444444444 offset=0 limit=2",
    ];
    assert_eq!(
        broker.asked(),
        ["schedules  offset=0 limit=1", "schedules  offset=0 limit=2"]
            .iter()
            .chain(&reads_of_the_kettle)
            .chain(&reads_of_the_kettle)
            .map(|asked| asked.to_string())
            .collect::<Vec<_>>()
    );
}
