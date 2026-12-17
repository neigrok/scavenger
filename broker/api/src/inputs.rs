use async_trait::async_trait;
use axum::body::{Body, Bytes};
use axum::extract::{FromRequest, FromRequestParts, OptionalFromRequest, Query, Request};
use axum::http::request::Parts;
use axum::http::{StatusCode, header};
use broker_actions::files::{ByteSource, ByteSourceError};
use broker_actions::repositories::Page;
use http_body_util::BodyExt;
use serde::de::{DeserializeOwned, IgnoredAny};

use crate::api_error::{ApiError, ErrorCode};

pub const MAX_JSON_BODY: usize = 1024 * 1024;

pub struct JsonBody(Bytes);

impl JsonBody {
    pub fn read<T: DeserializeOwned>(&self) -> Result<T, ApiError> {
        serde_json::from_slice(&self.0).map_err(|error| {
            ApiError::new(
                ErrorCode::Invalid,
                format!("the body breaks a rule: {error}"),
            )
        })
    }
}

impl<S: Send + Sync> FromRequest<S> for JsonBody {
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> Result<Self, ApiError> {
        let media_type = request
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(';').next())
            .map(str::trim);
        if media_type != Some("application/json") {
            return Err(ApiError::new(
                ErrorCode::BadRequest,
                "the body must be JSON, sent with `Content-Type: application/json`".to_string(),
            ));
        }

        let bytes = match Bytes::from_request(request, state).await {
            Ok(bytes) => bytes,
            Err(rejection) if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE => {
                return Err(ApiError::new(
                    ErrorCode::TooLarge,
                    "the body is over its 1 MiB limit".to_string(),
                ));
            }
            Err(rejection) => {
                return Err(ApiError::new(ErrorCode::BadRequest, rejection.body_text()));
            }
        };

        if let Err(error) = serde_json::from_slice::<IgnoredAny>(&bytes) {
            return Err(ApiError::new(
                ErrorCode::BadRequest,
                format!("the body isn't JSON: {error}"),
            ));
        }

        Ok(Self(bytes))
    }
}

// a body that may be left out
impl<S: Send + Sync> OptionalFromRequest<S> for JsonBody {
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> Result<Option<Self>, ApiError> {
        if !request.headers().contains_key(header::CONTENT_TYPE) {
            return Ok(None);
        }

        <Self as FromRequest<S>>::from_request(request, state).await.map(Some)
    }
}

pub struct FileBody {
    media_type: String,
    body: Body,
}

impl FileBody {
    pub fn media_type(&self) -> &str {
        &self.media_type
    }
}

impl<S: Send + Sync> FromRequest<S> for FileBody {
    type Rejection = ApiError;

    async fn from_request(request: Request, _state: &S) -> Result<Self, ApiError> {
        let media_type = match request.headers().get(header::CONTENT_TYPE) {
            None => "application/octet-stream",
            Some(value) => value.to_str().map_err(|_| {
                ApiError::new(
                    ErrorCode::BadRequest,
                    "Content-Type must be visible ASCII".to_string(),
                )
            })?,
        };

        Ok(Self {
            media_type: media_type.to_string(),
            body: request.into_body(),
        })
    }
}

#[async_trait]
impl ByteSource for FileBody {
    async fn next_chunk(&mut self) -> Result<Option<Bytes>, ByteSourceError> {
        while let Some(frame) = self.body.frame().await {
            let frame = frame.map_err(|error| ByteSourceError(error.into()))?;
            if let Ok(data) = frame.into_data() {
                return Ok(Some(data));
            }
        }

        Ok(None)
    }
}

pub struct QueryIn<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequestParts<S> for QueryIn<T> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        match Query::<T>::from_request_parts(parts, state).await {
            Ok(Query(value)) => Ok(Self(value)),
            Err(rejection) => Err(ApiError::new(ErrorCode::BadRequest, rejection.body_text())),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Limits {
    default: u64,
    max: u64,
}

impl Limits {
    pub fn lists() -> Self {
        Self {
            default: 50,
            max: 500,
        }
    }

    pub fn events() -> Self {
        Self {
            default: 100,
            max: 1000,
        }
    }

    pub fn limit(self, limit: Option<u64>) -> Result<u64, ApiError> {
        let limit = limit.unwrap_or(self.default);
        if !(1..=self.max).contains(&limit) {
            return Err(ApiError::new(
                ErrorCode::Invalid,
                format!("limit must be 1 to {}, not {limit}", self.max),
            ));
        }

        Ok(limit)
    }

    pub fn page(self, offset: Option<u64>, limit: Option<u64>) -> Result<Page, ApiError> {
        let offset = offset.unwrap_or(0);
        if offset > i64::MAX as u64 {
            return Err(ApiError::new(
                ErrorCode::Invalid,
                format!("offset must be at most {}, not {offset}", i64::MAX),
            ));
        }

        let limit = self.limit(limit)?;

        Ok(Page::new(offset, limit))
    }
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use axum::response::IntoResponse;
    use axum::routing::post;
    use axum::{Json, http};
    use http_body_util::BodyExt;
    use serde::Deserialize;
    use serde_json::{Value, json};
    use tower::ServiceExt;

    use super::{JsonBody, Limits};
    use crate::api_error::ApiError;
    use crate::identity::Clients;
    use crate::router::layered;
    use crate::testing::probe_state;
    use crate::wire::TextIn;

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct TaskIn {
        title: TextIn,
    }

    async fn read_task(body: JsonBody) -> Result<Json<String>, ApiError> {
        let task: TaskIn = body.read()?;

        Ok(Json(task.title.into_string()))
    }

    async fn send(
        router: &Router,
        content_type: Option<&str>,
        body: String,
    ) -> (StatusCode, Value) {
        let mut request = Request::post("/tasks");
        if let Some(content_type) = content_type {
            request = request.header(http::header::CONTENT_TYPE, content_type);
        }

        let response =
            router.clone().oneshot(request.body(Body::from(body)).unwrap()).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();

        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    #[tokio::test]
    async fn a_body_is_checked_for_json_then_size_then_rules() {
        let open = Router::new().route("/tasks", post(read_task));
        let router = layered(
            Router::new(),
            open,
            probe_state(Clients::new(vec![]).unwrap()),
        );
        let json_type = Some("application/json; charset=utf-8");
        let over_a_mebibyte = format!("{{\"title\": \"{}\"}}", "a".repeat(1024 * 1024));

        let read = send(&router, json_type, r#"{"title": "Big task"}"#.to_string()).await;
        let untyped = send(&router, None, r#"{"title": "Big task"}"#.to_string()).await;
        let broken = send(&router, json_type, r#"{"title": "#.to_string()).await;
        let too_large = send(&router, json_type, over_a_mebibyte).await;
        let rule_broken = send(
            &router,
            json_type,
            r#"{"title": "Big task", "colour": "red"}"#.to_string(),
        )
        .await;
        let nul = send(
            &router,
            json_type,
            r#"{"title": "Big\u0000task"}"#.to_string(),
        )
        .await;

        assert_eq!(
            [read, untyped, broken, too_large, rule_broken, nul],
            [
                (StatusCode::OK, json!("Big task")),
                (
                    StatusCode::BAD_REQUEST,
                    json!({
                        "error": "bad_request",
                        "message": "the body must be JSON, sent with `Content-Type: application/json`"
                    })
                ),
                (
                    StatusCode::BAD_REQUEST,
                    json!({
                        "error": "bad_request",
                        "message": "the body isn't JSON: EOF while parsing a value at line 1 column 10"
                    })
                ),
                (
                    StatusCode::PAYLOAD_TOO_LARGE,
                    json!({ "error": "too_large", "message": "the body is over its 1 MiB limit" })
                ),
                (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    json!({
                        "error": "invalid",
                        "message": "the body breaks a rule: unknown field `colour`, expected `title` at line 1 column 30"
                    })
                ),
                (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    json!({
                        "error": "invalid",
                        "message": "the body breaks a rule: a string can't hold the NUL character (\\u0000) at line 1 column 26"
                    })
                ),
            ]
        );
    }

    #[test]
    fn a_page_stays_within_its_limits() {
        let pages = [
            (None, None),
            (Some(100), Some(500)),
            (None, Some(0)),
            (None, Some(501)),
            (Some(9_223_372_036_854_775_808), None),
        ]
        .map(
            |(offset, limit)| match Limits::lists().page(offset, limit) {
                Ok(page) => Ok((page.offset(), page.limit())),
                Err(error) => Err(error.into_response().status()),
            },
        );

        assert_eq!(
            pages,
            [
                Ok((0, 50)),
                Ok((100, 500)),
                Err(StatusCode::UNPROCESSABLE_ENTITY),
                Err(StatusCode::UNPROCESSABLE_ENTITY),
                Err(StatusCode::UNPROCESSABLE_ENTITY),
            ]
        );
    }
}
