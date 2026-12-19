use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use maintenance_actions::chat::ChatError;
use maintenance_actions::repositories::StoreError;
use serde::Serialize;
use tracing::{error, warn};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    BadRequest,
    Unauthenticated,
    NotFound,
    Conflict,
    Invalid,
    // the operator's chat can't be reached: Telegram refused, or didn't answer
    ChatDown,
    Internal,
}

impl ErrorCode {
    pub fn status(self) -> StatusCode {
        match self {
            ErrorCode::BadRequest => StatusCode::BAD_REQUEST,
            ErrorCode::Unauthenticated => StatusCode::UNAUTHORIZED,
            ErrorCode::NotFound => StatusCode::NOT_FOUND,
            ErrorCode::Conflict => StatusCode::CONFLICT,
            ErrorCode::Invalid => StatusCode::UNPROCESSABLE_ENTITY,
            ErrorCode::ChatDown => StatusCode::BAD_GATEWAY,
            ErrorCode::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

#[derive(Debug)]
pub struct ApiError {
    code: ErrorCode,
    message: String,
}

#[derive(Serialize)]
struct ErrorOut {
    error: ErrorCode,
    message: String,
}

impl ApiError {
    pub fn new(code: ErrorCode, message: String) -> Self {
        Self { code, message }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        match self.code {
            ErrorCode::Internal => error!(message = self.message, "a request failed"),
            ErrorCode::ChatDown => warn!(
                message = self.message,
                "a request found the operator's chat down"
            ),
            ErrorCode::BadRequest
            | ErrorCode::Unauthenticated
            | ErrorCode::NotFound
            | ErrorCode::Conflict
            | ErrorCode::Invalid => {}
        }

        let out = ErrorOut {
            error: self.code,
            message: self.message,
        };

        (self.code.status(), Json(out)).into_response()
    }
}

impl From<StoreError> for ApiError {
    fn from(error: StoreError) -> Self {
        ApiError::new(ErrorCode::Internal, error.to_string())
    }
}

impl From<ChatError> for ApiError {
    fn from(error: ChatError) -> Self {
        ApiError::new(ErrorCode::ChatDown, error.to_string())
    }
}
