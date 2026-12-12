use std::time::Duration;

use axum::Json;
use axum::extract::State;
use broker_actions::events::read_events::{LogQuery, ReadEvents, ReadEventsError};
use broker_domain::event::{EventKind, LogId, Seq};
use serde_json::json;
use uuid::Uuid;

use crate::api_error::{ApiError, ErrorCode};
use crate::events::schemas::{EventsOut, EventsQueryIn};
use crate::inputs::{Limits, QueryIn};
use crate::router::ApiState;

pub async fn get_events(
    State(state): State<ApiState>,
    QueryIn(query): QueryIn<EventsQueryIn>,
) -> Result<Json<EventsOut>, ApiError> {
    let kinds = query
        .types
        .iter()
        .flat_map(|types| types.split(','))
        .filter(|name| !name.is_empty())
        .map(|name| {
            EventKind::from_name(name).ok_or_else(|| {
                ApiError::new(
                    ErrorCode::BadRequest,
                    format!("types names an unknown event type: {name}"),
                )
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let log_id = query
        .log_id
        .map(|log_id| {
            Uuid::parse_str(&log_id).map(LogId::new).map_err(|error| {
                ApiError::new(
                    ErrorCode::BadRequest,
                    format!("log_id {log_id:?} isn't a UUID: {error}"),
                )
            })
        })
        .transpose()?;
    let log_query = LogQuery {
        after: Seq::new(query.after.unwrap_or(0)),
        kinds,
        log_id,
        limit: Limits::events().limit(query.limit)?,
        wait: Duration::from_secs(30),
    };

    let page = ReadEvents::new(state.store(), state.shutdown()).run(&log_query).await?;

    Ok(Json(EventsOut::try_from(page)?))
}

impl From<ReadEventsError> for ApiError {
    fn from(error: ReadEventsError) -> Self {
        let message = error.to_string();

        match error {
            ReadEventsError::BeyondEnd {
                last_seq, log_id, ..
            }
            | ReadEventsError::OtherLog {
                last_seq, log_id, ..
            } => ApiError::new(ErrorCode::CursorUnknown, message)
                .with_detail("last_seq", json!(last_seq.value()))
                .with_detail("log_id", json!(log_id.value().to_string())),
            ReadEventsError::Store(error) => ApiError::from(error),
        }
    }
}
