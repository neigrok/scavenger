use std::time::Instant;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use broker_actions::files::ByteSource;
use broker_actions::slots::read_file::{ReadFile, ReadFileError};
use broker_domain::slot::FileReadError;
use serde_json::json;
use tracing::Span;

use crate::api_error::{ApiError, ErrorCode};
use crate::orders::schemas::parsed_order_id;
use crate::router::ApiState;
use crate::slots::schemas::parsed_slot_number;

pub async fn get_slot_file(
    State(state): State<ApiState>,
    Path((id, n, name)): Path<(String, String, String)>,
) -> Result<Response, ApiError> {
    let (Some(order_id), Some(n)) = (parsed_order_id(&id), parsed_slot_number(&n)) else {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!("order {id} has no slot {n}"),
        ));
    };

    let opened = ReadFile::new(state.store(), state.files()).run(order_id, n, &name).await?;

    let Ok(media_type) = HeaderValue::from_str(opened.file().media_type()) else {
        unreachable!("a media type was taken from a header as visible ASCII");
    };
    let headers = [
        (header::CONTENT_TYPE, media_type),
        (
            header::CONTENT_LENGTH,
            HeaderValue::from(opened.file().size()),
        ),
        (
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("sandbox"),
        ),
        (
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ),
        (
            header::CONTENT_DISPOSITION,
            HeaderValue::from_static("attachment"),
        ),
    ];
    let download = Download {
        size: opened.file().size(),
        bytes: opened.into_bytes(),
        sent: 0,
        started: Instant::now(),
        span: Span::current(),
    };
    let chunks = futures_util::stream::unfold(download, |mut download| async {
        match download.bytes.next_chunk().await {
            Ok(Some(chunk)) => {
                download.sent += chunk.len() as u64;
                Some((Ok(chunk), download))
            }
            Ok(None) => None,
            Err(error) => Some((Err(error), download)),
        }
    });

    Ok((headers, Body::from_stream(chunks)).into_response())
}

struct Download {
    bytes: Box<dyn ByteSource>,
    size: u64,
    sent: u64,
    started: Instant,
    span: Span,
}

impl Drop for Download {
    fn drop(&mut self) {
        let _entered = self.span.enter();
        tracing::info!(
            sent = self.sent,
            size = self.size,
            duration_ms = self.started.elapsed().as_micros() as f64 / 1000.0,
            "download ended"
        );
    }
}

impl From<ReadFileError> for ApiError {
    fn from(error: ReadFileError) -> Self {
        let message = error.to_string();

        match error {
            ReadFileError::UnknownSlot { .. } => ApiError::new(ErrorCode::NotFound, message),
            ReadFileError::Unserved(FileReadError::NotReady { .. }) => {
                ApiError::new(ErrorCode::SlotNotReady, message).with_detail("state", json!("open"))
            }
            ReadFileError::Unserved(FileReadError::Gone { .. } | FileReadError::Unknown { .. }) => {
                ApiError::new(ErrorCode::NotFound, message)
            }
            ReadFileError::Files(error) => ApiError::from(error),
            ReadFileError::Store(error) => ApiError::from(error),
        }
    }
}
