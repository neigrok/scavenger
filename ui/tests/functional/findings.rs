use std::sync::Arc;

use axum::http::StatusCode;
use serde_json::json;

use crate::harness::{FakeBroker, asked, get};

#[tokio::test]
async fn the_findings_page_lists_the_newest_first_with_photos_inline_and_other_files_linked() {
    let red_bicycle = json!({
        "order_id": "11111111-1111-1111-1111-111111111111",
        "n": 1,
        "holder": "finder-one",
        "reservation": "99999999-9999-9999-9999-999999999991",
        "state": "ready",
        "files": [
            {"name": "photos/front 1.jpg", "media_type": "image/jpeg", "size": 2048, "sha256": "00", "role": "photo"},
            {"name": "photos/back.jpg", "media_type": "image/jpeg", "size": 2048, "sha256": "00", "role": "photo"},
            {"name": "page.html", "media_type": "text/html", "size": 1536, "sha256": "00", "role": "page"},
        ],
        "reserved_at": "2026-01-01T10:00:00.000Z",
        "closed_at": "2026-01-01T10:01:00.000Z",
        "envelope": {"observed_at": "2026-01-01T10:00:00.000Z", "title": "Red bicycle", "url": "https://example.com/bike/1", "ref": "bike 1"},
        "posted_seq": 10,
    });
    let blue_kettle = json!({
        "order_id": "11111111-1111-1111-1111-111111111111",
        "n": 2,
        "holder": "finder-two",
        "reservation": "99999999-9999-9999-9999-999999999992",
        "state": "ready",
        "files": [{"name": "record.json", "media_type": "application/json", "size": 100, "sha256": "00", "role": null}],
        "reserved_at": "2026-01-01T11:00:00.000Z",
        "closed_at": "2026-01-01T11:01:00.000Z",
        "envelope": {"observed_at": "2026-01-01T11:00:00.000Z", "title": "Blue kettle", "url": "javascript:alert(1)", "ref": null},
        "posted_seq": 11,
    });
    let green_lamp = json!({
        "order_id": "22222222-2222-2222-2222-222222222222",
        "n": 1,
        "holder": "finder-one",
        "reservation": "99999999-9999-9999-9999-999999999993",
        "state": "ready",
        "files": [{"name": "lamp.png", "media_type": "image/png", "size": 4096, "sha256": "00", "role": null}],
        "reserved_at": "2026-01-01T12:00:00.000Z",
        "closed_at": "2026-01-01T12:01:00.000Z",
        "envelope": {"observed_at": "2026-01-01T12:00:00.000Z", "title": "Green lamp", "url": null, "ref": null},
        "posted_seq": 12,
    });
    let broker = Arc::new(FakeBroker::new(vec![red_bicycle, blue_kettle, green_lamp]));

    let answer = get(broker.clone(), "/?order=&series=&finder=finder-one&ref=").await;

    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(
        asked(&broker),
        [
            "finder=finder-one offset=0 limit=1",
            "finder=finder-one offset=0 limit=3"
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
            "ui-seeker",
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
            "Finder",
            "Ref",
            "Filter",
            "Clear",
            "Green lamp",
            "2026-01-01 12:00:00 UTC",
            "Finder",
            "finder-one",
            "Order",
            "22222222",
            "· slot 1",
            "Blue kettle",
            "2026-01-01 11:00:00 UTC",
            "Finder",
            "finder-two",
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
            "Finder",
            "finder-one",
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
            "/files/22222222-2222-2222-2222-222222222222/1/lamp.png",
            "/?finder=finder-one",
            "/orders/22222222-2222-2222-2222-222222222222",
            "/?finder=finder-two",
            "/orders/11111111-1111-1111-1111-111111111111",
            "/files/11111111-1111-1111-1111-111111111111/2/record.json",
            "/files/11111111-1111-1111-1111-111111111111/1/photos/front%201.jpg",
            "/files/11111111-1111-1111-1111-111111111111/1/photos/back.jpg",
            "/?finder=finder-one",
            "/orders/11111111-1111-1111-1111-111111111111",
            "/?ref=bike+1",
            "https://example.com/bike/1",
            "/files/11111111-1111-1111-1111-111111111111/1/page.html",
        ]
    );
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
