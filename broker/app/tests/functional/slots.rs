use axum::body::{Body, Bytes};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::macros::datetime;

use crate::harness::{TestBroker, streamed_body};

#[sqlx::test(migrator = "broker_store::MIGRATOR")]
async fn numbers_come_from_one_counter_across_counterparties_and_a_released_one_is_never_handed_out_again(
    pool: PgPool,
) {
    let broker = TestBroker::new(pool).await;
    let order = "/orders/a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d";
    let slots = format!("{order}/slots");
    let reservation = |id: &str, count: u32| json!({ "id": id, "count": count });
    let jane_reservation = "00000000-0000-4000-8000-0000000000aa";
    let joe_reservation = "00000000-0000-4000-8000-0000000000bb";
    let joe_second_reservation = "00000000-0000-4000-8000-0000000000cc";

    for counterparty in ["jane", "joe"] {
        let profile = json!({ "title": "Cars in Dubai" });
        broker
            .send(
                Method::PUT,
                "/counterparties/me",
                counterparty,
                Some(profile),
            )
            .await;
    }
    let camry = json!({
        "id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
        "active_until": "2026-01-01T10:00:00Z",
        "content": { "want": "Camry" }
    });
    broker.send(Method::POST, "/orders", "john", Some(camry)).await;
    for counterparty in ["jane", "joe"] {
        let yes = json!({ "answer": "yes" });
        broker
            .send(
                Method::PUT,
                &format!("{order}/answer"),
                counterparty,
                Some(yes),
            )
            .await;
    }

    let jane_reserved = broker
        .send(
            Method::POST,
            &slots,
            "jane",
            Some(reservation(jane_reservation, 2)),
        )
        .await;
    let joe_reserved = broker
        .send(
            Method::POST,
            &slots,
            "joe",
            Some(reservation(joe_reservation, 1)),
        )
        .await;
    let jane_repeated = broker
        .send(
            Method::POST,
            &slots,
            "jane",
            Some(reservation(jane_reservation, 2)),
        )
        .await;

    broker.set_clock(datetime!(2026-01-01 9:10 UTC));
    let release = format!("{slots}/2/release");
    let released = broker.send(Method::POST, &release, "jane", None).await;
    let released_again = broker.send(Method::POST, &release, "jane", None).await;
    let joe_reserved_after = broker
        .send(
            Method::POST,
            &slots,
            "joe",
            Some(reservation(joe_second_reservation, 1)),
        )
        .await;
    let (_, while_open) = broker.send(Method::GET, order, "john", None).await;

    broker.set_clock(datetime!(2026-01-01 9:30 UTC));
    broker.send(Method::POST, &format!("{order}/cancel"), "john", None).await;
    let (_, closed) = broker.send(Method::GET, order, "john", None).await;
    let (_, log) = broker.send(Method::GET, "/events?after=5", "john", None).await;

    assert_eq!(
        [jane_reserved, joe_reserved, jane_repeated],
        [
            (
                StatusCode::CREATED,
                json!({ "numbers": [1, 2], "events_seq": 6 })
            ),
            (
                StatusCode::CREATED,
                json!({ "numbers": [3], "events_seq": 7 })
            ),
            (
                StatusCode::OK,
                json!({ "numbers": [1, 2], "events_seq": 7 })
            ),
        ]
    );

    let released_slot = json!({
        "slot": {
            "order_id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
            "n": 2,
            "holder": "jane",
            "reservation": jane_reservation,
            "state": "released",
            "files": [],
            "reserved_at": "2026-01-01T09:00:00.000Z",
            "closed_at": "2026-01-01T09:10:00.000Z",
            "envelope": null,
            "posted_seq": null
        },
        "events_seq": 8
    });
    assert_eq!(
        [released, released_again, joe_reserved_after],
        [
            (StatusCode::OK, released_slot.clone()),
            (StatusCode::OK, released_slot),
            (
                StatusCode::CREATED,
                json!({ "numbers": [4], "events_seq": 9 })
            ),
        ]
    );

    let slots_open = |body: &Value| {
        let by_counterparty: Vec<(String, Value)> = body["offers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|offer| {
                (
                    offer["counterparty"].as_str().unwrap().to_string(),
                    offer["slots_open"].clone(),
                )
            })
            .collect();
        (by_counterparty, body["summary"]["slots_open"].clone())
    };
    assert_eq!(
        slots_open(&while_open),
        (
            vec![
                ("jane".to_string(), json!(1)),
                ("joe".to_string(), json!(2))
            ],
            json!(3)
        )
    );
    assert_eq!(
        slots_open(&closed),
        (
            vec![
                ("jane".to_string(), json!(0)),
                ("joe".to_string(), json!(0))
            ],
            json!(0)
        )
    );

    let events: Vec<(Value, Value)> = log["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| (event["type"].clone(), event["data"].clone()))
        .collect();
    assert_eq!(
        events,
        [
            (
                json!("slots.reserved"),
                json!({
                    "order_id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
                    "counterparty": "jane",
                    "reservation": jane_reservation,
                    "numbers": [1, 2]
                })
            ),
            (
                json!("slots.reserved"),
                json!({
                    "order_id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
                    "counterparty": "joe",
                    "reservation": joe_reservation,
                    "numbers": [3]
                })
            ),
            (
                json!("slot.released"),
                json!({
                    "order_id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
                    "n": 2,
                    "counterparty": "jane"
                })
            ),
            (
                json!("slots.reserved"),
                json!({
                    "order_id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
                    "counterparty": "joe",
                    "reservation": joe_second_reservation,
                    "numbers": [4]
                })
            ),
            (
                json!("order.ended"),
                json!({
                    "order_id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
                    "state": "cancelled",
                    "ended_at": "2026-01-01T09:30:00.000Z",
                    "summary": {
                        "answers": { "yes": 2, "no": 0, "none": 0 },
                        "findings": 0,
                        "slots_open": 0
                    }
                })
            ),
        ]
    );
}

#[sqlx::test(migrator = "broker_store::MIGRATOR")]
async fn the_holder_uploads_replaces_and_removes_files_until_its_slot_closes(pool: PgPool) {
    let broker = TestBroker::new(pool).await;
    let order = "/orders/a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d";
    let files = format!("{order}/slots/1/files");

    let profile = json!({ "title": "Cars in Dubai" });
    broker.send(Method::PUT, "/counterparties/me", "jane", Some(profile)).await;
    let camry = json!({
        "id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
        "active_until": "2026-01-01T10:00:00Z",
        "content": { "want": "Camry" }
    });
    broker.send(Method::POST, "/orders", "john", Some(camry)).await;
    let yes = json!({ "answer": "yes" });
    broker.send(Method::PUT, &format!("{order}/answer"), "jane", Some(yes)).await;
    let reservation = json!({ "id": "00000000-0000-4000-8000-0000000000aa", "count": 1 });
    broker
        .send(
            Method::POST,
            &format!("{order}/slots"),
            "jane",
            Some(reservation),
        )
        .await;

    let page_path = format!("{files}/page.html");
    let photo_path = format!("{files}/photos/1.jpg");
    let page = broker
        .upload(
            &page_path,
            "jane",
            Some("text/html"),
            Body::from("<p>Camry</p>"),
        )
        .await;
    let first_photo = broker
        .upload(
            &photo_path,
            "jane",
            Some("image/jpeg"),
            Body::from("first photo"),
        )
        .await;
    let second_photo = broker
        .upload(
            &format!("{files}/Photos/1.JPG"),
            "jane",
            None,
            Body::from("second photo"),
        )
        .await;
    let hung_up = Body::from_stream(futures_util::stream::iter([
        Ok(Bytes::from("third pho")),
        Err(std::io::Error::other("the counterparty hung up")),
    ]));
    let interrupted = broker.upload(&photo_path, "jane", None, hung_up).await;
    let removed = broker.send(Method::DELETE, &format!("{files}/PAGE.HTML"), "jane", None).await;
    let removed_again = broker.send(Method::DELETE, &page_path, "jane", None).await;

    let clash = broker
        .upload(
            &format!("{files}/photos"),
            "jane",
            None,
            Body::from("a folder"),
        )
        .await;
    let by_another = broker.upload(&page_path, "joe", None, Body::from("joe's page")).await;

    let (chunks, late_page) = streamed_body();
    let closing_while_streaming = async {
        chunks.send(Bytes::from("a late ")).await.unwrap();
        chunks.send(Bytes::from("page")).await.unwrap();
        broker.send(Method::POST, &format!("{order}/cancel"), "john", None).await;
        drop(chunks);
    };
    let (finished_after_close, ()) = tokio::join!(
        broker.upload(&page_path, "jane", None, late_page),
        closing_while_streaming
    );
    let stored = broker.stored_files();

    assert_eq!(
        [page, first_photo, second_photo],
        [
            (
                StatusCode::OK,
                json!({
                    "file": {
                        "name": "page.html",
                        "media_type": "text/html",
                        "size": 12,
                        "sha256": "a85192b4c2e4fded56b6a349226f67f8cff653adb4b2a856ea4de8430a22d8e8",
                        "role": null
                    },
                    "events_seq": 4
                })
            ),
            (
                StatusCode::OK,
                json!({
                    "file": {
                        "name": "photos/1.jpg",
                        "media_type": "image/jpeg",
                        "size": 11,
                        "sha256": "0fea0367afa2962538b3f8d456ed3466dff2e08c09bd4fa23e8ffea65909d08b",
                        "role": null
                    },
                    "events_seq": 4
                })
            ),
            (
                StatusCode::OK,
                json!({
                    "file": {
                        "name": "Photos/1.JPG",
                        "media_type": "application/octet-stream",
                        "size": 12,
                        "sha256": "56465c77b321069f39577693ce1d8d2fa8a95021f884ff90b4b35c603588aeb8",
                        "role": null
                    },
                    "events_seq": 4
                })
            ),
        ]
    );
    assert_eq!(
        interrupted,
        (
            StatusCode::BAD_REQUEST,
            json!({
                "error": "bad_request",
                "message": "the bytes stopped before their end: the counterparty hung up"
            })
        )
    );
    assert_eq!(
        [removed, removed_again],
        [
            (StatusCode::NO_CONTENT, Value::Null),
            (StatusCode::NO_CONTENT, Value::Null)
        ]
    );
    assert_eq!(stored, ["<p>Camry</p>", "first photo", "second photo"]);
    assert_eq!(
        [clash, by_another, finished_after_close],
        [
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                json!({
                    "error": "invalid",
                    "message": "file name \"photos\" and \"Photos/1.JPG\" can't share a slot: one would be a folder of the other"
                })
            ),
            (
                StatusCode::FORBIDDEN,
                json!({
                    "error": "not_holder",
                    "message": "slot 1 of order a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d is held by jane",
                    "holder": "jane"
                })
            ),
            (
                StatusCode::CONFLICT,
                json!({
                    "error": "slot_expired",
                    "message": "slot 1 of order a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d is expired, and only an open slot can change",
                    "state": "expired"
                })
            ),
        ]
    );
}

#[sqlx::test(migrator = "broker_store::MIGRATOR")]
async fn a_listing_page_becomes_a_finding_once_read_by_everyone_and_never_changed(pool: PgPool) {
    let broker = TestBroker::new(pool).await;
    let order = "/orders/a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d";

    let profile = json!({ "title": "Cars in Dubai" });
    broker.send(Method::PUT, "/counterparties/me", "jane", Some(profile)).await;
    let camry = json!({
        "id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
        "active_until": "2026-01-01T10:00:00Z",
        "content": { "want": "Camry" }
    });
    broker.send(Method::POST, "/orders", "john", Some(camry)).await;
    let yes = json!({ "answer": "yes" });
    broker.send(Method::PUT, &format!("{order}/answer"), "jane", Some(yes)).await;
    let reservation = json!({ "id": "00000000-0000-4000-8000-0000000000aa", "count": 2 });
    broker
        .send(
            Method::POST,
            &format!("{order}/slots"),
            "jane",
            Some(reservation),
        )
        .await;

    let files = [
        ("page.html", "text/html", "<html>Camry</html>"),
        ("record.json", "application/json", "{\"price\":52000}"),
        ("photo-1.jpg", "image/jpeg", "a photo"),
        (
            "offer.jsonld",
            "application/ld+json",
            "{\"@type\":\"Offer\"}",
        ),
    ];
    for (name, media_type, body) in files {
        let path = format!("{order}/slots/1/files/{name}");
        broker.upload(&path, "jane", Some(media_type), Body::from(body)).await;
    }

    let page_path = format!("{order}/slots/1/files/page.html");
    let before_ready = broker.send(Method::GET, &page_path, "john", None).await;

    let envelope = json!({
        "observed_at": "2026-01-01T09:15:00Z",
        "title": "Toyota Camry 2020 SE, 84,000 km",
        "url": "https://example.com/ad/123",
        "ref": "123",
        "roles": {
            "page.html": "page",
            "record.json": "record",
            "photo-1.jpg": "photo",
            "offer.jsonld": "body"
        }
    });
    let ready_path = format!("{order}/slots/1/ready");
    broker.set_clock(datetime!(2026-01-01 9:20 UTC));
    let (chunks, second_photo) = streamed_body();
    let ready_while_streaming = async {
        chunks.send(Bytes::from("another ")).await.unwrap();
        chunks.send(Bytes::from("photo")).await.unwrap();
        let ready = broker.send(Method::POST, &ready_path, "jane", Some(envelope.clone())).await;
        drop(chunks);
        ready
    };
    let second_photo_path = format!("{order}/slots/1/files/photo-2.jpg");
    let (streamed, ready) = tokio::join!(
        broker.upload(&second_photo_path, "jane", None, second_photo),
        ready_while_streaming
    );

    let page = broker.download(&format!("{order}/slots/1/files/PAGE.HTML"), "john").await;
    let missing = broker.send(Method::GET, &second_photo_path, "john", None).await;

    broker.set_clock(datetime!(2026-01-01 10:00:00.001 UTC));
    let late = broker
        .send(
            Method::POST,
            &format!("{order}/slots/2/ready"),
            "jane",
            Some(envelope.clone()),
        )
        .await;
    let slots = format!("{order}/slots");
    let (_, expired_slots) =
        broker.send(Method::GET, &format!("{slots}?state=expired"), "john", None).await;
    let (_, open_slots) =
        broker.send(Method::GET, &format!("{slots}?state=open"), "john", None).await;
    let retried = broker.send(Method::POST, &ready_path, "jane", Some(envelope.clone())).await;
    let mut cheaper = envelope;
    cheaper["title"] = json!("Toyota Camry 2020 SE, 84,000 km, now cheaper");
    let changed = broker.send(Method::POST, &ready_path, "jane", Some(cheaper)).await;
    let expired = broker
        .send(
            Method::GET,
            &format!("{order}/slots/2/files/page.html"),
            "john",
            None,
        )
        .await;
    let (_, one_slot) = broker.send(Method::GET, &format!("{slots}/1"), "john", None).await;
    let (_, by_counterparty) =
        broker.send(Method::GET, "/findings?counterparty=jane", "john", None).await;
    let (_, by_ref) = broker.send(Method::GET, "/findings?ref=123", "john", None).await;
    let (_, by_another_ref) = broker.send(Method::GET, "/findings?ref=124", "john", None).await;
    let (_, log) = broker
        .send(
            Method::GET,
            "/events?after=4&types=finding.posted",
            "john",
            None,
        )
        .await;

    let finding_files = json!([
        {
            "name": "offer.jsonld",
            "media_type": "application/ld+json",
            "size": 17,
            "sha256": "14a3ae36041ec1093df28e22d8935f623064922b3e9181307eeb12f1a81d94b4",
            "role": "body"
        },
        {
            "name": "page.html",
            "media_type": "text/html",
            "size": 18,
            "sha256": "5a1dec8fb43c425d437d739267fe3d793b8f7b2d188b93e95c038f0caa6a79a3",
            "role": "page"
        },
        {
            "name": "photo-1.jpg",
            "media_type": "image/jpeg",
            "size": 7,
            "sha256": "d4e24d749a4fe2f161af2de913c0402b04e3ae287dafd0f9dbfa4a5c56c69285",
            "role": "photo"
        },
        {
            "name": "record.json",
            "media_type": "application/json",
            "size": 15,
            "sha256": "cd3cf83fbc06675794c0c2a6f73296f5c62e4217fa14f9ffb3bbd0f8b844e3f7",
            "role": "record"
        }
    ]);
    let stored_envelope = json!({
        "observed_at": "2026-01-01T09:15:00.000Z",
        "title": "Toyota Camry 2020 SE, 84,000 km",
        "url": "https://example.com/ad/123",
        "ref": "123"
    });
    let finding = json!({
        "order_id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
        "n": 1,
        "holder": "jane",
        "reservation": "00000000-0000-4000-8000-0000000000aa",
        "state": "ready",
        "files": finding_files,
        "reserved_at": "2026-01-01T09:00:00.000Z",
        "closed_at": "2026-01-01T09:20:00.000Z",
        "envelope": stored_envelope,
        "posted_seq": 5
    });
    assert_eq!(
        [ready, streamed, late, retried, changed],
        [
            (StatusCode::OK, json!({ "slot": finding, "events_seq": 5 })),
            (
                StatusCode::CONFLICT,
                json!({
                    "error": "slot_ready",
                    "message": "slot 1 of order a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d is ready, and only an open slot can change",
                    "state": "ready"
                })
            ),
            (
                StatusCode::CONFLICT,
                json!({
                    "error": "slot_expired",
                    "message": "slot 2 of order a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d is expired, and only an open slot can change",
                    "state": "expired"
                })
            ),
            (StatusCode::OK, json!({ "slot": finding, "events_seq": 6 })),
            (
                StatusCode::CONFLICT,
                json!({
                    "error": "slot_ready",
                    "message": "slot 1 of order a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d is ready, and only an open slot can change",
                    "state": "ready"
                })
            ),
        ]
    );
    assert_eq!(
        page,
        (
            StatusCode::OK,
            vec![
                ("content-disposition".to_string(), "attachment".to_string()),
                ("content-length".to_string(), "18".to_string()),
                ("content-security-policy".to_string(), "sandbox".to_string()),
                ("content-type".to_string(), "text/html".to_string()),
                ("x-content-type-options".to_string(), "nosniff".to_string()),
            ],
            "<html>Camry</html>".to_string()
        )
    );
    assert_eq!(
        [before_ready, missing, expired],
        [
            (
                StatusCode::CONFLICT,
                json!({
                    "error": "slot_not_ready",
                    "message": "slot 1 of order a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d is open, and its files are served once it is ready",
                    "state": "open"
                })
            ),
            (
                StatusCode::NOT_FOUND,
                json!({
                    "error": "not_found",
                    "message": "slot 1 of order a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d has no file \"photo-2.jpg\""
                })
            ),
            (
                StatusCode::NOT_FOUND,
                json!({
                    "error": "not_found",
                    "message": "slot 2 of order a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d is expired, and its files were deleted"
                })
            ),
        ]
    );
    assert_eq!(
        [expired_slots, open_slots],
        [
            json!({
                "items": [{
                    "order_id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
                    "n": 2,
                    "holder": "jane",
                    "reservation": "00000000-0000-4000-8000-0000000000aa",
                    "state": "expired",
                    "files": [],
                    "reserved_at": "2026-01-01T09:00:00.000Z",
                    "closed_at": "2026-01-01T10:00:00.000Z",
                    "envelope": null,
                    "posted_seq": null
                }],
                "offset": 0,
                "limit": 50,
                "total": 1,
                "events_seq": 5
            }),
            json!({ "items": [], "offset": 0, "limit": 50, "total": 0, "events_seq": 5 }),
        ]
    );
    assert_eq!(one_slot, json!({ "slot": finding, "events_seq": 6 }));
    assert_eq!(
        [by_counterparty, by_ref, by_another_ref],
        [
            json!({ "items": [finding], "offset": 0, "limit": 50, "total": 1, "events_seq": 6 }),
            json!({ "items": [finding], "offset": 0, "limit": 50, "total": 1, "events_seq": 6 }),
            json!({ "items": [], "offset": 0, "limit": 50, "total": 0, "events_seq": 6 }),
        ]
    );
    assert_eq!(
        log["events"],
        json!([{
            "seq": 5,
            "type": "finding.posted",
            "at": "2026-01-01T09:20:00.000Z",
            "data": {
                "order_id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
                "n": 1,
                "counterparty": "jane",
                "owner": "john",
                "series": null,
                "envelope": stored_envelope,
                "files": finding_files
            }
        }])
    );
}

#[sqlx::test(migrator = "broker_store::MIGRATOR")]
async fn a_counterparty_sends_only_what_it_never_posted_and_repeats_a_finding_by_its_fingerprint(
    pool: PgPool,
) {
    let broker = TestBroker::new(pool).await;
    let order = "/orders/a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d";
    let ad = "a".repeat(64);
    let front = "1".repeat(64);
    let back = "2".repeat(64);

    let camry = json!({
        "id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
        "active_until": "2026-01-01T10:00:00Z",
        "content": { "want": "Camry" }
    });
    for client in ["jane", "joe"] {
        let profile = json!({ "title": "Cars in Dubai" });
        broker.send(Method::PUT, "/counterparties/me", client, Some(profile)).await;
    }
    broker.send(Method::POST, "/orders", "john", Some(camry)).await;
    for client in ["jane", "joe"] {
        let yes = json!({ "answer": "yes" });
        broker.send(Method::PUT, &format!("{order}/answer"), client, Some(yes)).await;
    }
    let reservation = json!({ "id": "00000000-0000-4000-8000-0000000000aa", "count": 2 });
    let slots = format!("{order}/slots");
    broker.send(Method::POST, &slots, "jane", Some(reservation)).await;

    // the first finding sends its photo, and the second only one more
    let front_path = format!("{order}/slots/1/files/photo-1.jpg");
    let back_path = format!("{order}/slots/2/files/photo-2.jpg");
    broker
        .upload(
            &front_path,
            "jane",
            Some("image/jpeg"),
            Body::from("the front"),
        )
        .await;
    let first = json!({
        "observed_at": "2026-01-01T09:00:00Z",
        "title": "Toyota Camry 2020, 52,000 AED",
        "ref": "123",
        "roles": { "photo-1.jpg": "photo" },
        "fingerprint": ad,
        "fingerprints": { "photo-1.jpg": front }
    });
    broker
        .send(
            Method::POST,
            &format!("{order}/slots/1/ready"),
            "jane",
            Some(first),
        )
        .await;

    let asked = json!({ "fingerprints": [front, back] });
    let known = broker.send(Method::POST, "/files/known", "jane", Some(asked.clone())).await;
    let known_to_another = broker.send(Method::POST, "/files/known", "joe", Some(asked)).await;

    broker
        .upload(
            &back_path,
            "jane",
            Some("image/jpeg"),
            Body::from("the back"),
        )
        .await;
    let second = json!({
        "observed_at": "2026-01-01T09:00:00Z",
        "title": "Toyota Camry 2020, 50,000 AED",
        "ref": "123",
        "roles": { "photo-1.jpg": "photo", "photo-2.jpg": "photo" },
        "fingerprints": { "photo-1.jpg": front, "photo-2.jpg": back }
    });
    let cheaper = broker
        .send(
            Method::POST,
            &format!("{order}/slots/2/ready"),
            "jane",
            Some(second),
        )
        .await;

    // the third is the first again, and says so twice
    let repeat = json!({
        "id": "00000000-0000-4000-8000-0000000000bb",
        "fingerprint": ad,
        "observed_at": "2026-01-01T09:30:00Z"
    });
    let findings = format!("{order}/findings");
    let repeated = broker.send(Method::POST, &findings, "jane", Some(repeat.clone())).await;
    let again = broker.send(Method::POST, &findings, "jane", Some(repeat.clone())).await;
    let by_another = broker.send(Method::POST, &findings, "joe", Some(repeat)).await;
    let (_, _, copied) =
        broker.download(&format!("{order}/slots/3/files/photo-1.jpg"), "john").await;

    let names = |slot: &Value| {
        let files = slot["slot"]["files"].as_array().unwrap().iter();
        let files = files.map(|file| (file["name"].clone(), file["role"].clone()));

        files.collect::<Vec<_>>()
    };
    let photo = |name: &str| (json!(name), json!("photo"));
    assert_eq!(
        known.1["known"],
        json!([{ "fingerprint": front, "media_type": "image/jpeg", "size": 9 }])
    );
    assert_eq!(known_to_another.1["known"], json!([]));
    assert_eq!(
        (cheaper.0, names(&cheaper.1)),
        (
            StatusCode::OK,
            vec![photo("photo-2.jpg"), photo("photo-1.jpg")]
        )
    );
    assert_eq!(
        (repeated.0, names(&repeated.1)),
        (StatusCode::CREATED, vec![photo("photo-1.jpg")])
    );
    assert_eq!(
        repeated.1["slot"]["envelope"],
        json!({
            "observed_at": "2026-01-01T09:30:00.000Z",
            "title": "Toyota Camry 2020, 52,000 AED",
            "url": null,
            "ref": "123"
        })
    );
    assert_eq!(copied, "the front");
    assert_eq!(
        (again.0, &again.1["error"]),
        (StatusCode::CONFLICT, &json!("slot_ready"))
    );
    assert_eq!(
        (by_another.0, &by_another.1["error"]),
        (StatusCode::NOT_FOUND, &json!("fingerprint_unknown"))
    );
    assert_eq!(broker.stored_blobs(), 2);
}
