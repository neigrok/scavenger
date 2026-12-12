use std::sync::Arc;

use axum::http::StatusCode;

use crate::harness::{FakeBroker, get};

#[tokio::test]
async fn a_file_streams_from_the_broker_so_it_shows_but_never_runs_as_the_ui() {
    let broker = Arc::new(FakeBroker::new(Vec::new()));

    let photo = get(
        broker.clone(),
        "/files/11111111-1111-1111-1111-111111111111/1/photos/front%201.jpg",
    )
    .await;
    let missing = get(
        broker,
        "/files/11111111-1111-1111-1111-111111111111/1/gone.jpg",
    )
    .await;

    let headers: Vec<(&str, &str)> = photo
        .headers
        .iter()
        .map(|(name, value)| (name.as_str(), value.to_str().unwrap()))
        .collect();
    assert_eq!(
        (photo.status, headers, photo.body.as_str()),
        (
            StatusCode::OK,
            vec![
                ("content-type", "image/jpeg"),
                ("content-length", "10"),
                ("content-security-policy", "sandbox"),
                ("x-content-type-options", "nosniff"),
                ("content-disposition", "attachment"),
                ("cache-control", "private, max-age=31536000, immutable"),
            ],
            "jpeg bytes",
        )
    );
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(
        missing.main(),
        [
            "Not found",
            "not_found: order 11111111-1111-1111-1111-111111111111 has no file gone.jpg in slot 1",
        ]
    );
}
