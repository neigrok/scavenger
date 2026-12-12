use axum::http::StatusCode;

use crate::harness::{FakeBroker, get};

#[tokio::test]
async fn the_home_page_shows_the_broker_it_reached_and_says_plainly_when_it_cant() {
    let reached = get(FakeBroker::at(336), "/").await;
    let unreachable = get(FakeBroker::down(), "/").await;

    assert_eq!(
        reached,
        (
            StatusCode::OK,
            vec![
                "Connected · scavenger".to_string(),
                "scavenger".to_string(),
                "Findings".to_string(),
                "Orders".to_string(),
                "Schedules".to_string(),
                "Log".to_string(),
                "as".to_string(),
                "ui-seeker".to_string(),
                "http://broker.test".to_string(),
                "seq 336".to_string(),
                "Connected".to_string(),
                "Broker".to_string(),
                "http://broker.test".to_string(),
                "Acts as".to_string(),
                "ui-seeker".to_string(),
                "Log".to_string(),
                "seq 336".to_string(),
            ]
        )
    );
    assert_eq!(
        unreachable,
        (
            StatusCode::BAD_GATEWAY,
            vec![
                "The broker can't be reached · scavenger".to_string(),
                "scavenger".to_string(),
                "Findings".to_string(),
                "Orders".to_string(),
                "Schedules".to_string(),
                "Log".to_string(),
                "The broker can't be reached".to_string(),
                "the broker at http://broker.test can't be reached: connection refused".to_string(),
            ]
        )
    );
}
