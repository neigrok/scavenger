use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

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

    let schedule = |sent: &Value, active_for: &str, state: &str| {
        json!({
            "id": "5c4b3a29-1e0f-4d8c-9b7a-6f5e4d3c2b1a",
            "seeker": "john-seeker",
            "template": sent["template"],
            "cron": sent["cron"],
            "active_for": active_for,
            "state": state,
            "current_order": null,
            "last_error": null
        })
    };
    let hourly_in = |state: &str| schedule(&hourly, "PT3H", state);
    let daily_in = |state: &str| schedule(&daily, "P1D", state);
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
                json!({ "schedule": hourly_in("running"), "events_seq": 1 })
            ),
            (
                StatusCode::OK,
                json!({ "schedule": hourly_in("running"), "events_seq": 1 })
            ),
            (
                StatusCode::OK,
                json!({ "schedule": daily_in("running"), "events_seq": 2 })
            ),
            (
                StatusCode::OK,
                json!({ "schedule": daily_in("paused"), "events_seq": 3 })
            ),
            (
                StatusCode::OK,
                json!({ "schedule": daily_in("paused"), "events_seq": 3 })
            ),
            (
                StatusCode::OK,
                json!({ "schedule": daily_in("running"), "events_seq": 4 })
            ),
            (
                StatusCode::OK,
                json!({ "schedule": daily_in("ended"), "events_seq": 5 })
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
    assert_eq!(log["events"][1]["data"], daily_in("running"));
}
