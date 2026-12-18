use std::sync::Arc;

use axum::http::StatusCode;
use time::macros::datetime;
use uuid::uuid;

use crate::harness::{FakeBroker, FindingOf, get};

#[tokio::test]
async fn the_findings_page_lists_the_newest_first_with_photos_inline_and_other_files_linked() {
    let red_bicycle = FindingOf {
        order: uuid!("11111111-1111-1111-1111-111111111111"),
        n: 1,
        counterparty: "jane",
        title: "Red bicycle",
        observed_at: datetime!(2026-01-01 10:00 UTC),
        url: Some("https://example.com/bike/1"),
        reference: Some("bike 1"),
        files: vec![
            ("photos/front 1.jpg", "image/jpeg", 2048),
            ("photos/back.jpg", "image/jpeg", 2048),
            ("page.html", "text/html", 1536),
        ],
        posted_seq: 10,
    };
    let blue_kettle = FindingOf {
        order: uuid!("11111111-1111-1111-1111-111111111111"),
        n: 2,
        counterparty: "joe",
        title: "Blue kettle",
        observed_at: datetime!(2026-01-01 11:00 UTC),
        url: Some("javascript:alert(1)"),
        reference: None,
        files: vec![("record.json", "application/json", 100)],
        posted_seq: 11,
    };
    let green_lamp = FindingOf {
        order: uuid!("22222222-2222-2222-2222-222222222222"),
        n: 1,
        counterparty: "jane",
        title: "Green lamp",
        observed_at: datetime!(2026-01-01 12:00 UTC),
        url: None,
        reference: None,
        files: vec![("lamp.png", "image/png", 4096)],
        posted_seq: 12,
    };
    let broker = Arc::new(FakeBroker::new(vec![
        red_bicycle.build(),
        blue_kettle.build(),
        green_lamp.build(),
    ]));

    let answer = get(broker.clone(), "/?order=&series=&counterparty=jane&ref=").await;

    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(
        answer.live().as_deref(),
        Some("/live/findings?counterparty=jane&since=500&log=big-log")
    );
    assert_eq!(
        broker.asked(),
        [
            "counterparty=jane offset=0 limit=1",
            "counterparty=jane offset=0 limit=3"
        ]
    );
    assert_eq!(
        answer.header(),
        [
            "Findings · scavenger",
            "scavenger",
            "Findings",
            "Orders",
            "Schedules",
            "Log",
            "as",
            "ui",
            "http://broker.test/",
            "seq 500",
        ]
    );
    assert_eq!(
        answer.main(),
        [
            "Findings",
            "1–3 of 3, newest first",
            "Order",
            "Series",
            "Counterparty",
            "Ref",
            "Filter",
            "Clear",
            "This page missed a stretch of the log.",
            "Reload",
            "Green lamp",
            "2026-01-01 12:00:00 UTC",
            "Counterparty",
            "jane",
            "Order",
            "22222222",
            "· slot 1",
            "Blue kettle",
            "2026-01-01 11:00:00 UTC",
            "Counterparty",
            "joe",
            "Order",
            "11111111",
            "· slot 2",
            "Found at",
            "javascript:alert(1)",
            "record.json",
            "application/json · 100 B",
            "2 photos",
            "Red bicycle",
            "2026-01-01 10:00:00 UTC",
            "Counterparty",
            "jane",
            "Order",
            "11111111",
            "· slot 1",
            "Ref",
            "bike 1",
            "Found at",
            "https://example.com/bike/1",
            "page.html",
            "text/html · 1.5 KiB",
        ]
    );
    assert_eq!(
        answer.links(),
        [
            "/",
            "/?counterparty=jane",
            "/files/22222222-2222-2222-2222-222222222222/1/lamp.png",
            "/?counterparty=jane",
            "/orders/22222222-2222-2222-2222-222222222222",
            "/?counterparty=joe",
            "/orders/11111111-1111-1111-1111-111111111111",
            "/files/11111111-1111-1111-1111-111111111111/2/record.json",
            "/files/11111111-1111-1111-1111-111111111111/1/photos/front%201.jpg",
            "/files/11111111-1111-1111-1111-111111111111/1/photos/back.jpg",
            "/?counterparty=jane",
            "/orders/11111111-1111-1111-1111-111111111111",
            "/?ref=bike+1",
            "https://example.com/bike/1",
            "/files/11111111-1111-1111-1111-111111111111/1/page.html",
        ]
    );
}

#[tokio::test]
async fn older_pages_count_back_from_the_end_the_first_page_saw() {
    let titles = [
        "Finding 1",
        "Finding 2",
        "Finding 3",
        "Finding 4",
        "Finding 5",
        "Finding 6",
        "Finding 7",
        "Finding 8",
        "Finding 9",
        "Finding 10",
        "Finding 11",
        "Finding 12",
        "Finding 13",
        "Finding 14",
        "Finding 15",
        "Finding 16",
        "Finding 17",
        "Finding 18",
        "Finding 19",
        "Finding 20",
        "Finding 21",
        "Finding 22",
        "Finding 23",
        "Finding 24",
        "Finding 25",
    ];
    let findings = titles
        .iter()
        .zip(1..)
        .map(|(title, seq)| {
            let finding = FindingOf {
                order: uuid!("11111111-1111-1111-1111-111111111111"),
                n: seq,
                counterparty: "jane",
                title,
                observed_at: datetime!(2026-01-01 10:00 UTC),
                url: None,
                reference: None,
                files: vec![],
                posted_seq: seq,
            };
            finding.build()
        })
        .collect();
    let broker = Arc::new(FakeBroker::new(findings));

    let newest = get(broker.clone(), "/").await;
    let older = get(broker.clone(), "/?upto=5").await;

    assert_eq!(
        newest.titles(),
        [
            "Finding 25",
            "Finding 24",
            "Finding 23",
            "Finding 22",
            "Finding 21",
            "Finding 20",
            "Finding 19",
            "Finding 18",
            "Finding 17",
            "Finding 16",
            "Finding 15",
            "Finding 14",
            "Finding 13",
            "Finding 12",
            "Finding 11",
            "Finding 10",
            "Finding 9",
            "Finding 8",
            "Finding 7",
            "Finding 6",
        ]
    );
    assert_eq!(newest.pager(), ["/?upto=5"]);
    assert_eq!(
        older.titles(),
        [
            "Finding 5",
            "Finding 4",
            "Finding 3",
            "Finding 2",
            "Finding 1"
        ]
    );
    assert_eq!(older.pager(), ["/"]);
    assert_eq!(
        (newest.live().as_deref(), older.live()),
        (Some("/live/findings?since=500&log=big-log"), None)
    );
    assert_eq!(
        broker.asked(),
        [
            " offset=0 limit=1",
            " offset=5 limit=20",
            " offset=0 limit=1",
            " offset=0 limit=5"
        ]
    );
}

#[tokio::test]
async fn an_address_the_ui_cant_read_is_answered_in_its_own_words_without_asking_the_broker() {
    let broker = Arc::new(FakeBroker::new(Vec::new()));

    let mistyped = get(broker.clone(), "/?order=abc&counterparty=jane").await;
    let unreadable = get(broker.clone(), "/?upto=abc").await;
    let climbing = get(
        broker.clone(),
        "/files/11111111-1111-1111-1111-111111111111/1/..%2F..%2F..%2Fcounterparties",
    )
    .await;
    let not_an_order = get(broker.clone(), "/files/abc/1/photo.jpg").await;

    assert_eq!(
        (mistyped.status, mistyped.main()),
        (
            StatusCode::BAD_REQUEST,
            vec![
                "Findings".to_string(),
                "Order: \"abc\" isn't an order id".to_string(),
                "Order".to_string(),
                "Series".to_string(),
                "Counterparty".to_string(),
                "Ref".to_string(),
                "Filter".to_string(),
                "Clear".to_string(),
            ]
        )
    );
    assert_eq!(
        (unreadable.status, unreadable.main()),
        (
            StatusCode::BAD_REQUEST,
            vec![
                "This address can't be read".to_string(),
                "Failed to deserialize query string: upto: invalid digit found in string"
                    .to_string(),
            ]
        )
    );
    assert_eq!(
        (climbing.status, climbing.main()),
        (
            StatusCode::NOT_FOUND,
            vec![
                "No such file".to_string(),
                "\"../../../counterparties\" isn't a file name: it has a `.` or `..` segment"
                    .to_string(),
            ]
        )
    );
    assert_eq!(
        (not_an_order.status, not_an_order.main()),
        (
            StatusCode::NOT_FOUND,
            vec![
                "No such file".to_string(),
                "\"abc\" isn't an order id".to_string()
            ]
        )
    );
    assert_eq!(broker.asked(), Vec::<String>::new());
}

#[tokio::test]
async fn a_page_the_broker_cant_answer_says_why_plainly() {
    let answer = get(Arc::new(FakeBroker::unreachable()), "/").await;

    assert_eq!(answer.status, StatusCode::BAD_GATEWAY);
    assert_eq!(
        answer.main(),
        [
            "The broker can't be reached",
            "the broker at http://broker.test/ can't be reached: connection refused",
        ]
    );
}
