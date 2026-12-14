use axum::body::Body;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::macros::datetime;

use crate::harness::TestBroker;

#[sqlx::test(migrator = "broker_store::MIGRATOR")]
async fn a_schedule_is_changed_paused_and_resumed_by_its_seeker_until_it_ends_for_good(
    pool: PgPool,
) {
    let broker = TestBroker::new(pool).await;
    let path = "/schedules/5c4b3a29-1e0f-4d8c-9b7a-6f5e4d3c2b1a";
    let hourly = json!({
        "template": { "want": "Camry", "price": 1.50e2 },
        "cron": "0 * * * *",
        "active_for": "PT3H"
    });
    let hourly_again = json!({
        "id": "5c4b3a29-1e0f-4d8c-9b7a-6f5e4d3c2b1a",
        "template": { "price": 150, "want": "Camry" },
        "cron": "0  *  *  *  *",
        "active_for": "PT180M",
        "state": "paused"
    });
    let daily = json!({
        "template": { "want": "Camry" },
        "cron": "30 9 * * mon-fri",
        "active_for": "P1D"
    });
    let daily_with = |field: &str, value: Value| {
        let mut changed = daily.clone();
        changed[field] = value;
        Some(changed)
    };

    let created = broker.send(Method::PUT, path, "john-seeker", Some(hourly.clone())).await;
    let repeated = broker.send(Method::PUT, path, "john-seeker", Some(hourly_again)).await;
    let by_another_seeker =
        broker.send(Method::PUT, path, "mary-seeker", Some(daily.clone())).await;
    let by_a_finder = broker.send(Method::PUT, path, "jane-finder", Some(daily.clone())).await;
    let mut refused = Vec::new();
    for invalid in [
        daily_with("template", json!(["Camry"])),
        daily_with("cron", json!("30 9 * *")),
        daily_with("cron", json!("0 0 30 2 *")),
        daily_with("active_for", json!("P1M")),
        daily_with("active_for", json!("PT30S")),
    ] {
        let (status, body) = broker.send(Method::PUT, path, "john-seeker", invalid).await;
        refused.push((status, body["message"].clone()));
    }
    let changed = broker.send(Method::PUT, path, "john-seeker", Some(daily.clone())).await;

    let pause = format!("{path}/pause");
    let resume = format!("{path}/resume");
    let paused = broker.send(Method::POST, &pause, "john-seeker", None).await;
    let paused_again = broker.send(Method::POST, &pause, "john-seeker", None).await;
    let resumed = broker.send(Method::POST, &resume, "john-seeker", None).await;
    let ended = broker.send(Method::DELETE, path, "john-seeker", None).await;
    let ended_again = broker.send(Method::DELETE, path, "john-seeker", None).await;

    let retried = broker.send(Method::PUT, path, "john-seeker", Some(daily.clone())).await;
    let changed_after_end =
        broker.send(Method::PUT, path, "john-seeker", Some(hourly.clone())).await;
    let resumed_after_end = broker.send(Method::POST, &resume, "john-seeker", None).await;

    let marys = json!({
        "template": { "want": "Civic" },
        "cron": "0 12 * * *",
        "active_for": "PT1H"
    });
    let marys_path = "/schedules/6d5c4b3a-2f1e-4e9d-8c7b-7a6f5e4d3c2b";
    broker.send(Method::PUT, marys_path, "mary-seeker", Some(marys)).await;
    let (_, everyone) = broker.send(Method::GET, "/schedules", "zoe-finder", None).await;
    let (_, ended_ones) =
        broker.send(Method::GET, "/schedules?state=ended", "zoe-finder", None).await;
    let (_, marys_only) = broker
        .send(
            Method::GET,
            "/schedules?seeker=mary-seeker",
            "zoe-finder",
            None,
        )
        .await;
    let (_, log) = broker.send(Method::GET, "/events?after=0", "zoe-finder", None).await;

    let schedule = |sent: &Value, active_for: &str, state: &str, next_fire_at: Value| {
        json!({
            "id": "5c4b3a29-1e0f-4d8c-9b7a-6f5e4d3c2b1a",
            "seeker": "john-seeker",
            "template": sent["template"],
            "cron": sent["cron"],
            "active_for": active_for,
            "state": state,
            "current_order": null,
            "next_fire_at": next_fire_at,
            "last_error": null
        })
    };
    let hourly_running = schedule(
        &hourly,
        "PT3H",
        "running",
        json!("2026-01-01T10:00:00.000Z"),
    );
    let daily_running = schedule(&daily, "P1D", "running", json!("2026-01-01T09:30:00.000Z"));
    let daily_paused = schedule(&daily, "P1D", "paused", Value::Null);
    let daily_ended = schedule(&daily, "P1D", "ended", Value::Null);
    assert_eq!(
        [
            created,
            repeated,
            changed,
            paused,
            paused_again,
            resumed,
            retried
        ],
        [
            (
                StatusCode::CREATED,
                json!({ "schedule": hourly_running, "events_seq": 1 })
            ),
            (
                StatusCode::OK,
                json!({ "schedule": hourly_running, "events_seq": 1 })
            ),
            (
                StatusCode::OK,
                json!({ "schedule": daily_running, "events_seq": 2 })
            ),
            (
                StatusCode::OK,
                json!({ "schedule": daily_paused, "events_seq": 3 })
            ),
            (
                StatusCode::OK,
                json!({ "schedule": daily_paused, "events_seq": 3 })
            ),
            (
                StatusCode::OK,
                json!({ "schedule": daily_running, "events_seq": 4 })
            ),
            (
                StatusCode::OK,
                json!({ "schedule": daily_ended, "events_seq": 5 })
            ),
        ]
    );
    assert_eq!(
        [
            by_another_seeker,
            by_a_finder,
            changed_after_end,
            resumed_after_end
        ],
        [
            (
                StatusCode::FORBIDDEN,
                json!({
                    "error": "not_owner",
                    "message": "schedule 5c4b3a29-1e0f-4d8c-9b7a-6f5e4d3c2b1a belongs to john-seeker"
                })
            ),
            (
                StatusCode::FORBIDDEN,
                json!({
                    "error": "wrong_role",
                    "message": "jane-finder is a finder; only a seeker can make this request"
                })
            ),
            (
                StatusCode::CONFLICT,
                json!({
                    "error": "schedule_ended",
                    "message": "schedule 5c4b3a29-1e0f-4d8c-9b7a-6f5e4d3c2b1a has ended, and an ended schedule never changes"
                })
            ),
            (
                StatusCode::CONFLICT,
                json!({
                    "error": "schedule_ended",
                    "message": "schedule 5c4b3a29-1e0f-4d8c-9b7a-6f5e4d3c2b1a has ended, and an ended schedule never changes"
                })
            ),
        ]
    );
    assert_eq!(
        refused,
        [
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                json!("template must be a JSON object")
            ),
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                json!("cron must have 5 fields, minute hour day-of-month month day-of-week, not 4")
            ),
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                json!("cron \"0 0 30 2 *\" never fires: no date matches it")
            ),
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                json!(
                    "active_for must be a duration in days, hours, minutes and seconds, like PT3H or P1D, not \"P1M\""
                )
            ),
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                json!("active_for must be at least PT1M, not PT30S")
            ),
        ]
    );
    assert_eq!(
        [ended.0, ended_again.0],
        [StatusCode::NO_CONTENT, StatusCode::NO_CONTENT]
    );

    let seekers_and_states = |page: &Value| -> Vec<(String, String)> {
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| {
                (
                    item["seeker"].as_str().unwrap().to_string(),
                    item["state"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    };
    assert_eq!(
        [
            seekers_and_states(&everyone),
            seekers_and_states(&ended_ones),
            seekers_and_states(&marys_only)
        ],
        [
            vec![
                ("john-seeker".to_string(), "ended".to_string()),
                ("mary-seeker".to_string(), "running".to_string())
            ],
            vec![("john-seeker".to_string(), "ended".to_string())],
            vec![("mary-seeker".to_string(), "running".to_string())],
        ]
    );

    let changes: Vec<(u64, String, String)> = log["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| {
            (
                event["seq"].as_u64().unwrap(),
                event["type"].as_str().unwrap().to_string(),
                event["data"]["state"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        changes,
        [
            (1, "schedule.changed".to_string(), "running".to_string()),
            (2, "schedule.changed".to_string(), "running".to_string()),
            (3, "schedule.changed".to_string(), "paused".to_string()),
            (4, "schedule.changed".to_string(), "running".to_string()),
            (5, "schedule.changed".to_string(), "ended".to_string()),
            (6, "schedule.changed".to_string(), "running".to_string()),
        ]
    );
    assert_eq!(log["events"][1]["data"], daily_running);
}

#[sqlx::test(migrator = "broker_store::MIGRATOR")]
async fn a_schedules_orders_and_their_findings_are_read_by_its_series(pool: PgPool) {
    let broker = TestBroker::new(pool).await;
    let schedule = "/schedules/5c4b3a29-1e0f-4d8c-9b7a-6f5e4d3c2b1a";
    let series = "5c4b3a29-1e0f-4d8c-9b7a-6f5e4d3c2b1a";

    let profile = json!({ "title": "Cars in Dubai" });
    broker.send(Method::PUT, "/finders/me", "jane-finder", Some(profile)).await;
    let hourly = json!({
        "template": { "want": "Camry" },
        "cron": "0 * * * *",
        "active_for": "PT2H"
    });
    broker.send(Method::PUT, schedule, "john-seeker", Some(hourly)).await;

    broker.set_clock(datetime!(2026-01-01 10:00 UTC));
    broker.run_due_schedules().await;
    let (_, first_run) = broker.send(Method::GET, schedule, "john-seeker", None).await;
    let first_order = first_run["schedule"]["current_order"].as_str().unwrap().to_string();
    let order = format!("/orders/{first_order}");

    let yes = json!({ "answer": "yes" });
    broker
        .send(
            Method::PUT,
            &format!("{order}/answer"),
            "jane-finder",
            Some(yes),
        )
        .await;
    let reservation = json!({ "id": "00000000-0000-4000-8000-0000000000aa", "count": 1 });
    broker
        .send(
            Method::POST,
            &format!("{order}/slots"),
            "jane-finder",
            Some(reservation),
        )
        .await;
    let page = format!("{order}/slots/1/files/page.html");
    broker
        .upload(
            &page,
            "jane-finder",
            Some("text/html"),
            Body::from("<html>Camry</html>"),
        )
        .await;
    let envelope = json!({
        "observed_at": "2026-01-01T10:05:00Z",
        "title": "Toyota Camry 2020 SE",
        "url": "https://example.com/ad/123",
        "roles": { "page.html": "page" }
    });
    broker
        .send(
            Method::POST,
            &format!("{order}/slots/1/ready"),
            "jane-finder",
            Some(envelope),
        )
        .await;

    broker.set_clock(datetime!(2026-01-01 11:00 UTC));
    broker.run_due_schedules().await;
    let (_, second_run) = broker.send(Method::GET, schedule, "john-seeker", None).await;
    let second_order = second_run["schedule"]["current_order"].as_str().unwrap().to_string();

    let (_, orders) = broker
        .send(
            Method::GET,
            &format!("/orders?series={series}"),
            "zoe-finder",
            None,
        )
        .await;
    let (_, hand_published) = broker
        .send(
            Method::GET,
            "/orders?series=6d5c4b3a-2f1e-4e9d-8c7b-7a6f5e4d3c2b",
            "zoe-finder",
            None,
        )
        .await;
    let (_, findings) = broker
        .send(
            Method::GET,
            &format!("/findings?series={series}"),
            "zoe-finder",
            None,
        )
        .await;
    let (_, log) = broker.send(Method::GET, "/events?after=0", "zoe-finder", None).await;
    let unreadable = broker.send(Method::GET, "/findings?series=weekly", "zoe-finder", None).await;

    let in_series: Vec<(String, String, String)> = orders["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|order| {
            (
                order["id"].as_str().unwrap().to_string(),
                order["series"].as_str().unwrap().to_string(),
                order["state"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    let types: Vec<&str> = log["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["type"].as_str().unwrap())
        .collect();
    let posted = log["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|event| event["type"] == "finding.posted")
        .unwrap();
    assert_eq!(
        in_series,
        [
            (
                first_order.clone(),
                series.to_string(),
                "cancelled".to_string()
            ),
            (second_order, series.to_string(), "active".to_string()),
        ]
    );
    assert_eq!(hand_published["items"], json!([]));
    let finding_slots: Vec<(&str, u64)> = findings["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|finding| {
            (
                finding["order_id"].as_str().unwrap(),
                finding["n"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(finding_slots, [(first_order.as_str(), 1)]);
    assert_eq!(
        (
            posted["data"]["order_id"].as_str(),
            posted["data"]["series"].as_str()
        ),
        (Some(first_order.as_str()), Some(series))
    );
    assert_eq!(
        types,
        [
            "finder.registered",
            "schedule.changed",
            "order.published",
            "schedule.changed",
            "offer.answered",
            "slots.reserved",
            "finding.posted",
            "order.ended",
            "order.published",
            "schedule.changed",
        ]
    );
    assert_eq!(
        unreadable,
        (
            StatusCode::BAD_REQUEST,
            json!({
                "error": "bad_request",
                "message": "Failed to deserialize query string: series: an id is a UUID, not \"weekly\""
            })
        )
    );
}

#[sqlx::test(migrator = "broker_store::MIGRATOR")]
async fn a_schedule_runs_a_change_at_once_when_its_seeker_asks_and_a_repeat_changes_nothing(
    pool: PgPool,
) {
    let broker = TestBroker::new(pool).await;
    let schedule = "/schedules/5c4b3a29-1e0f-4d8c-9b7a-6f5e4d3c2b1a";
    let run = format!("{schedule}/run");
    let series = "5c4b3a29-1e0f-4d8c-9b7a-6f5e4d3c2b1a";
    let asked = json!({ "order": "00000000-0000-4000-8000-000000000001" });

    let hourly = |want: &str| {
        json!({
            "template": { "want": want },
            "cron": "0 * * * *",
            "active_for": "PT2H"
        })
    };
    broker.send(Method::PUT, schedule, "john-seeker", Some(hourly("Camry"))).await;

    broker.set_clock(datetime!(2026-01-01 10:00 UTC));
    broker.run_due_schedules().await;
    let (_, scheduled) = broker.send(Method::GET, schedule, "john-seeker", None).await;
    let scheduled_order = scheduled["schedule"]["current_order"].as_str().unwrap().to_string();

    broker.set_clock(datetime!(2026-01-01 10:20 UTC));
    broker
        .send(
            Method::PUT,
            schedule,
            "john-seeker",
            Some(hourly("Camry 2020")),
        )
        .await;
    let ran = broker.send(Method::POST, &run, "john-seeker", Some(asked.clone())).await;
    let repeated = broker.send(Method::POST, &run, "john-seeker", Some(asked.clone())).await;
    let repeated_by_another =
        broker.send(Method::POST, &run, "mary-seeker", Some(asked.clone())).await;
    let fresh = json!({ "order": "00000000-0000-4000-8000-000000000002" });
    let by_another = broker.send(Method::POST, &run, "mary-seeker", Some(fresh.clone())).await;

    broker
        .send(
            Method::POST,
            &format!("{schedule}/pause"),
            "john-seeker",
            None,
        )
        .await;
    let retried_while_paused = broker.send(Method::POST, &run, "john-seeker", Some(asked)).await;
    let while_paused = broker.send(Method::POST, &run, "john-seeker", Some(fresh)).await;

    let (_, orders) = broker
        .send(
            Method::GET,
            &format!("/orders?series={series}"),
            "zoe-finder",
            None,
        )
        .await;
    let (_, log) = broker.send(Method::GET, "/events?after=0", "zoe-finder", None).await;

    let as_of = |state: &str, next_fire_at: Value, events_seq: u64| {
        json!({
            "schedule": {
                "id": series,
                "seeker": "john-seeker",
                "template": { "want": "Camry 2020" },
                "cron": "0 * * * *",
                "active_for": "PT2H",
                "state": state,
                "current_order": "00000000-0000-4000-8000-000000000001",
                "next_fire_at": next_fire_at,
                "last_error": null
            },
            "events_seq": events_seq
        })
    };
    let running = as_of("running", json!("2026-01-01T11:00:00.000Z"), 7);
    assert_eq!(
        [ran, repeated, retried_while_paused],
        [
            (StatusCode::OK, running.clone()),
            (StatusCode::OK, running),
            (StatusCode::OK, as_of("paused", Value::Null, 8))
        ]
    );
    assert_eq!(
        [repeated_by_another, by_another, while_paused],
        [
            (
                StatusCode::CONFLICT,
                json!({
                    "error": "id_conflict",
                    "message": "order 00000000-0000-4000-8000-000000000001 was published by john-seeker"
                })
            ),
            (
                StatusCode::FORBIDDEN,
                json!({
                    "error": "not_owner",
                    "message": "schedule 5c4b3a29-1e0f-4d8c-9b7a-6f5e4d3c2b1a belongs to john-seeker"
                })
            ),
            (
                StatusCode::CONFLICT,
                json!({
                    "error": "schedule_paused",
                    "message": "schedule 5c4b3a29-1e0f-4d8c-9b7a-6f5e4d3c2b1a is paused, and a paused schedule doesn't run"
                })
            )
        ]
    );

    let in_series: Vec<(&str, &str, &str, &str)> = orders["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|order| {
            (
                order["id"].as_str().unwrap(),
                order["content"]["want"].as_str().unwrap(),
                order["state"].as_str().unwrap(),
                order["active_until"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        in_series,
        [
            (
                scheduled_order.as_str(),
                "Camry",
                "cancelled",
                "2026-01-01T12:00:00.000Z"
            ),
            (
                "00000000-0000-4000-8000-000000000001",
                "Camry 2020",
                "active",
                "2026-01-01T12:20:00.000Z"
            ),
        ]
    );

    let types: Vec<&str> = log["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["type"].as_str().unwrap())
        .collect();
    assert_eq!(
        types,
        [
            "schedule.changed",
            "order.published",
            "schedule.changed",
            "schedule.changed",
            "order.ended",
            "order.published",
            "schedule.changed",
            "schedule.changed",
        ]
    );
}
