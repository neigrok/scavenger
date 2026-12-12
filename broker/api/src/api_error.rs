use axum::Json;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use broker_actions::store::StoreError;
use serde::Serialize;
use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    BadRequest,
    Unauthenticated,
    WrongRole,
    NotOwner,
    NotInAudience,
    NotFound,
    IdConflict,
    OrderNotActive,
    AnswerFinal,
    NeedsYes,
    CursorUnknown,
    TooLarge,
    Invalid,
    Internal,
}

impl ErrorCode {
    pub fn status(self) -> StatusCode {
        match self {
            ErrorCode::BadRequest => StatusCode::BAD_REQUEST,
            ErrorCode::Unauthenticated => StatusCode::UNAUTHORIZED,
            ErrorCode::WrongRole | ErrorCode::NotOwner | ErrorCode::NotInAudience => {
                StatusCode::FORBIDDEN
            }
            ErrorCode::NotFound => StatusCode::NOT_FOUND,
            ErrorCode::IdConflict
            | ErrorCode::OrderNotActive
            | ErrorCode::AnswerFinal
            | ErrorCode::NeedsYes
            | ErrorCode::CursorUnknown => StatusCode::CONFLICT,
            ErrorCode::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            ErrorCode::Invalid => StatusCode::UNPROCESSABLE_ENTITY,
            ErrorCode::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

#[derive(Debug)]
pub struct ApiError {
    code: ErrorCode,
    message: String,
    details: Map<String, Value>,
}

#[derive(Serialize)]
pub struct ErrorOut {
    error: ErrorCode,
    message: String,
    #[serde(flatten)]
    details: Map<String, Value>,
}

impl ApiError {
    pub fn new(code: ErrorCode, message: String) -> Self {
        Self {
            code,
            message,
            details: Map::new(),
        }
    }

    pub fn with_detail(mut self, key: &str, value: Value) -> Self {
        self.details.insert(key.to_string(), value);
        self
    }
}

impl From<StoreError> for ApiError {
    fn from(error: StoreError) -> Self {
        tracing::error!(%error, "the store failed");

        ApiError::new(
            ErrorCode::Internal,
            "the broker couldn't complete this request; its log says why".to_string(),
        )
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = self.code.status();
        let body = Json(ErrorOut {
            error: self.code,
            message: self.message,
            details: self.details,
        });
        let mut response = (status, body).into_response();

        match self.code {
            ErrorCode::Unauthenticated => {
                let challenge = HeaderValue::from_static("Bearer");
                response.headers_mut().insert(header::WWW_AUTHENTICATE, challenge);
            }
            ErrorCode::BadRequest
            | ErrorCode::WrongRole
            | ErrorCode::NotOwner
            | ErrorCode::NotInAudience
            | ErrorCode::NotFound
            | ErrorCode::IdConflict
            | ErrorCode::OrderNotActive
            | ErrorCode::AnswerFinal
            | ErrorCode::NeedsYes
            | ErrorCode::CursorUnknown
            | ErrorCode::TooLarge
            | ErrorCode::Invalid
            | ErrorCode::Internal => {}
        }

        response
    }
}
