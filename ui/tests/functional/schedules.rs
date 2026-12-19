use std::sync::Arc;

use axum::http::StatusCode;
use counterparty::placing::ids::{ClientId, OrderId, ScheduleId};
use counterparty::placing::orders::{Content, OrderEnd};
use counterparty::placing::port::BrokerError;
use counterparty::placing::schedules::{Schedule, SchedulePhase, ScheduleTerms};
use time::macros::datetime;
use uuid::uuid;

use crate::harness::{FakeBroker, OrderOf, get, post};

#[tokio::test]
async fn lists_schedules_and_shows_one_with_its_current_order_and_its_orders() {
    let weekly_kettle = Schedule::new(
        ScheduleId::new(uuid!("44444444-4444-4444-4444-444444444444")),
        ClientId::new("ui".to_string()),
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
        ClientId::new("john".to_string()),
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
        owner: "ui",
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
        owner: "ui",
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
            "Make a schedule",
            "1–2 of 2, newest first",
            "State",
            "any",
            "running",
            "paused",
            "ended",
            "Owner",
            "Filter",
            "Schedule",
            "Owner",
            "State",
            "Cron",
            "Active for",
            "Template",
            "Next run",
            "55555555-5555-5555-5555-555555555555",
            "john",
            "ended",
            "*/10 * * * *",
            "PT10M",
            r#"{"want":"Red bicycle"}"#,
            "never",
            "44444444-4444-4444-4444-444444444444",
            "ui",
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
            "/schedules/new",
            "/schedules/55555555-5555-5555-5555-555555555555",
            "/schedules?owner=john",
            "/schedules/44444444-4444-4444-4444-444444444444",
            "/schedules?owner=ui",
        ]
    );
    assert_eq!(
        (refused.status, refused.main()[2].as_str(), refused.header()),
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
            .chain(["as", "ui", "http://broker.test/"])
            .map(str::to_string)
            .collect()
        )
    );

    let kettle = [
        "Schedule 44444444-4444-4444-4444-444444444444",
        "running",
        "Id",
        "44444444-4444-4444-4444-444444444444",
        "Owner",
        "ui",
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
        "Change",
        "Pause",
        "End…",
        "Template",
        r#"{"want": "Blue kettle"}"#,
        "Orders",
        "1–2 of 2, newest first",
        "Published",
        "Order",
        "Owner",
        "State",
        "Content",
        "Ends",
        "2026-01-12 09:00:00 UTC",
        "22222222",
        "ui",
        "expired",
        r#"{"want": "Blue kettle"}"#,
        "expired 2026-01-19 09:00:00 UTC",
        "2026-01-05 09:00:00 UTC",
        "11111111",
        "ui",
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
            "/schedules?owner=ui",
            "/orders/22222222-2222-2222-2222-222222222222",
            "/schedules/44444444-4444-4444-4444-444444444444/edit",
            "/schedules/44444444-4444-4444-4444-444444444444/end",
            "/orders/22222222-2222-2222-2222-222222222222",
            "/orders?owner=ui",
            "/orders/11111111-1111-1111-1111-111111111111",
            "/orders?owner=ui",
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
            "Owner",
            "john",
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

#[tokio::test]
async fn makes_a_schedule_then_changes_pauses_resumes_and_ends_it() {
    let broker = Arc::new(FakeBroker::with_schedules(vec![], vec![]));
    let ui = "http://127.0.0.1:7701";
    let lamp_page = "/schedules/66666666-6666-6666-6666-666666666661";
    let made_form = [
        ("id", "66666666-6666-6666-6666-666666666661"),
        ("template", r#"{"want": "Green lamp"}"#),
        ("cron", "0 9 * * mon"),
        ("active_for", "P7D"),
    ];
    let changed_form = [
        ("template", r#"{"want": "Green lamp", "max_price": 40}"#),
        ("cron", "0 18 * * fri"),
        ("active_for", "P2D"),
    ];

    let drawn = get(broker.clone(), "/schedules/new").await;
    let made = post(broker.clone(), "/schedules", ui, &made_form).await;
    let made_again = post(broker.clone(), "/schedules", ui, &made_form).await;
    let running = get(broker.clone(), lamp_page).await;

    let editing = get(broker.clone(), &format!("{lamp_page}/edit")).await;
    let changed = post(broker.clone(), lamp_page, ui, &changed_form).await;
    let paused = post(broker.clone(), &format!("{lamp_page}/pause"), ui, &[]).await;
    let shown_paused = get(broker.clone(), lamp_page).await;
    let resumed = post(broker.clone(), &format!("{lamp_page}/resume"), ui, &[]).await;

    let asked_to_end = get(broker.clone(), &format!("{lamp_page}/end")).await;
    let ended = post(broker.clone(), &format!("{lamp_page}/end"), ui, &[]).await;
    let shown_ended = get(broker.clone(), lamp_page).await;
    let paused_after_end = post(broker.clone(), &format!("{lamp_page}/pause"), ui, &[]).await;
    let edited_after_end = get(broker.clone(), &format!("{lamp_page}/edit")).await;
    let listed = get(broker.clone(), "/schedules").await;

    assert_eq!(drawn.status, StatusCode::OK);
    assert_eq!(
        drawn.main(),
        [
            "Make a schedule",
            "Start from",
            "things on offer",
            "a market",
            "a report",
            "research",
            "Template, the content of each order, a JSON object, sent as typed",
            "{\n  \"answer\": \"items\",\n  \"want\": \"\"\n}",
            "Cron, five fields in UTC: minute hour day-of-month month day-of-week",
            "Active for, each order's duration, at least PT1M",
            "Make",
        ]
    );
    assert_eq!(
        drawn.inputs(),
        [
            (
                "id".to_string(),
                "66666666-6666-6666-6666-666666666661".to_string()
            ),
            ("cron".to_string(), "0 9 * * *".to_string()),
            ("active_for".to_string(), "PT1H".to_string()),
        ]
    );

    let redirects = [&made, &made_again, &changed, &paused, &resumed, &ended]
        .map(|reply| (reply.status, reply.headers["location"].to_str().unwrap()));
    assert_eq!(redirects, [(StatusCode::SEE_OTHER, lamp_page); 6]);

    assert_eq!(
        running.main(),
        [
            "Schedule 66666666-6666-6666-6666-666666666661",
            "running",
            "Id",
            "66666666-6666-6666-6666-666666666661",
            "Owner",
            "ui",
            "Cron",
            "0 9 * * mon",
            "UTC",
            "Active for",
            "P7D",
            "Next run",
            "2026-01-02 09:00:00 UTC",
            "Latest order",
            "none yet",
            "Change",
            "Pause",
            "End…",
            "Template",
            r#"{"want": "Green lamp"}"#,
            "Orders",
            "No orders yet.",
        ]
    );
    let forms = [
        &drawn,
        &running,
        &editing,
        &shown_paused,
        &asked_to_end,
        &shown_ended,
    ]
    .map(|page| page.actions());
    assert_eq!(
        forms,
        [
            vec!["/schedules"],
            vec!["/schedules/66666666-6666-6666-6666-666666666661/pause"],
            vec!["/schedules/66666666-6666-6666-6666-666666666661"],
            vec!["/schedules/66666666-6666-6666-6666-666666666661/resume"],
            vec!["/schedules/66666666-6666-6666-6666-666666666661/end"],
            vec![],
        ]
    );
    assert_eq!(
        editing.main(),
        [
            "Change schedule 66666666-6666-6666-6666-666666666661",
            "Template, the content of each order, a JSON object, sent as typed",
            r#"{"want": "Green lamp"}"#,
            "Cron, five fields in UTC: minute hour day-of-month month day-of-week",
            "Active for, each order's duration, at least PT1M",
            "Save",
        ]
    );
    assert_eq!(
        editing.inputs(),
        [
            ("cron".to_string(), "0 9 * * mon".to_string()),
            ("active_for".to_string(), "P7D".to_string()),
        ]
    );
    assert_eq!(
        shown_paused.main(),
        [
            "Schedule 66666666-6666-6666-6666-666666666661",
            "paused",
            "Id",
            "66666666-6666-6666-6666-666666666661",
            "Owner",
            "ui",
            "Cron",
            "0 18 * * fri",
            "UTC",
            "Active for",
            "P2D",
            "Next run",
            "none while paused",
            "Latest order",
            "none yet",
            "Change",
            "Resume",
            "End…",
            "Template",
            r#"{"want": "Green lamp", "max_price": 40}"#,
            "Orders",
            "No orders yet.",
        ]
    );
    assert_eq!(
        asked_to_end.main(),
        [
            "End schedule 66666666-6666-6666-6666-666666666661?",
            "An ended schedule never runs again, and can't be changed, paused or resumed. \
             Its latest order runs out on its own.",
            "End this schedule",
            "Keep it",
        ]
    );
    assert_eq!(
        shown_ended.main(),
        [
            "Schedule 66666666-6666-6666-6666-666666666661",
            "ended",
            "Id",
            "66666666-6666-6666-6666-666666666661",
            "Owner",
            "ui",
            "Cron",
            "0 18 * * fri",
            "UTC",
            "Active for",
            "P2D",
            "Next run",
            "never",
            "Latest order",
            "none",
            "Template",
            r#"{"want": "Green lamp", "max_price": 40}"#,
            "Orders",
            "No orders.",
        ]
    );

    assert_eq!(
        (paused_after_end.status, paused_after_end.main()),
        (
            StatusCode::CONFLICT,
            vec![
                "The broker refused to pause this schedule".to_string(),
                "schedule_ended: schedule 66666666-6666-6666-6666-666666666661 has ended"
                    .to_string(),
            ]
        )
    );
    assert_eq!(
        (edited_after_end.status, edited_after_end.main()),
        (
            StatusCode::CONFLICT,
            vec![
                "This schedule has ended".to_string(),
                "an ended schedule never runs again, and can't be changed, paused or resumed"
                    .to_string(),
            ]
        )
    );
    assert_eq!(
        listed.links(),
        [
            "/schedules/new",
            "/schedules/66666666-6666-6666-6666-666666666661",
            "/schedules?owner=ui",
        ]
    );

    let made_by_the_form = r#"save schedule 66666666-6666-6666-6666-666666666661 "0 9 * * mon" for P7D: {"want": "Green lamp"}"#;
    let read_the_lamp = "schedule 66666666-6666-6666-6666-666666666661";
    let read_its_orders = "orders series=66666666-6666-6666-6666-666666666661 offset=0 limit=1";
    assert_eq!(
        broker.asked(),
        [
            made_by_the_form,
            made_by_the_form,
            read_the_lamp,
            read_its_orders,
            read_the_lamp,
            read_the_lamp,
            r#"save schedule 66666666-6666-6666-6666-666666666661 "0 18 * * fri" for P2D: {"want": "Green lamp", "max_price": 40}"#,
            "pause schedule 66666666-6666-6666-6666-666666666661",
            read_the_lamp,
            read_its_orders,
            "resume schedule 66666666-6666-6666-6666-666666666661",
            read_the_lamp,
            "end schedule 66666666-6666-6666-6666-666666666661",
            read_the_lamp,
            read_its_orders,
            "pause schedule 66666666-6666-6666-6666-666666666661",
            read_the_lamp,
            "schedules  offset=0 limit=1",
            "schedules  offset=0 limit=1",
        ]
    );
}

#[tokio::test]
async fn keeps_the_schedule_form_when_the_broker_refuses_it() {
    let someone_elses = Schedule::new(
        ScheduleId::new(uuid!("77777777-7777-7777-7777-777777777777")),
        ClientId::new("john".to_string()),
        ScheduleTerms::new(
            Content::typed(r#"{"want": "Red bicycle"}"#.to_string()).unwrap(),
            "*/10 * * * *".to_string(),
            "PT10M".to_string(),
        ),
        SchedulePhase::Paused,
        None,
        None,
    );
    let broker = Arc::new(FakeBroker::with_schedules(vec![someone_elses], vec![]));
    let ui = "http://127.0.0.1:7701";
    let form = |id: &'static str, cron: &'static str| {
        [
            ("id", id),
            ("template", r#"{"want": "Green lamp"}"#),
            ("cron", cron),
            ("active_for", "P7D"),
        ]
    };

    broker.fail_next(BrokerError::Refused {
        status: StatusCode::UNPROCESSABLE_ENTITY,
        code: "invalid".to_string(),
        message: r#"the cron "every monday" can't be read: expected 5 fields"#.to_string(),
    });
    let refused_cron = post(
        broker.clone(),
        "/schedules",
        ui,
        &form("66666666-6666-6666-6666-666666666661", "every monday"),
    )
    .await;
    let on_a_taken_id = post(
        broker.clone(),
        "/schedules",
        ui,
        &form("77777777-7777-7777-7777-777777777777", "0 9 * * mon"),
    )
    .await;
    let editing_someone_elses = get(
        broker.clone(),
        "/schedules/77777777-7777-7777-7777-777777777777/edit",
    )
    .await;

    let form_text = |note: &[&'static str]| {
        let form = [
            "Template, the content of each order, a JSON object, sent as typed",
            r#"{"want": "Green lamp"}"#,
            "Cron, five fields in UTC: minute hour day-of-month month day-of-week",
            "Active for, each order's duration, at least PT1M",
            "Make",
        ];
        let start_from = [
            "Start from",
            "things on offer",
            "a market",
            "a report",
            "research",
        ];
        [&["Make a schedule"], note, &start_from, &form].concat()
    };
    let form_inputs = |id: &str, cron: &str| {
        [("id", id), ("cron", cron), ("active_for", "P7D")]
            .map(|(name, value)| (name.to_string(), value.to_string()))
    };

    assert_eq!(refused_cron.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        refused_cron.main(),
        form_text(&[
            "invalid",
            r#"the cron "every monday" can't be read: expected 5 fields"#
        ])
    );
    assert_eq!(
        refused_cron.inputs(),
        form_inputs("66666666-6666-6666-6666-666666666661", "every monday")
    );

    assert_eq!(on_a_taken_id.status, StatusCode::CONFLICT);
    assert_eq!(
        on_a_taken_id.main(),
        form_text(&[
            "not_owner",
            "schedule 77777777-7777-7777-7777-777777777777 is john's",
            "The form has a new id: send it again to make the schedule under it.",
        ])
    );
    assert_eq!(
        on_a_taken_id.inputs(),
        form_inputs("66666666-6666-6666-6666-666666666661", "0 9 * * mon")
    );

    assert_eq!(
        (editing_someone_elses.status, editing_someone_elses.main()),
        (
            StatusCode::FORBIDDEN,
            vec![
                "This schedule isn't the UI's".to_string(),
                "it is john's, and the UI acts as ui".to_string(),
            ]
        )
    );

    assert_eq!(
        broker.asked(),
        [
            r#"save schedule 66666666-6666-6666-6666-666666666661 "every monday" for P7D: {"want": "Green lamp"}"#,
            r#"save schedule 77777777-7777-7777-7777-777777777777 "0 9 * * mon" for P7D: {"want": "Green lamp"}"#,
            "schedule 77777777-7777-7777-7777-777777777777",
        ]
    );
}
