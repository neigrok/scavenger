use std::sync::Arc;

use axum::extract::{FromRequestParts, Request, State};
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use axum::middleware::Next;
use axum::response::Response;
use broker_domain::client::{ClientId, MalformedClientId};
use clients::clients_file::ClientsFile;
use subtle::ConstantTimeEq;
use tracing::Span;

use crate::api_error::{ApiError, ErrorCode};
use crate::router::ApiState;

pub struct Token(String);

impl Token {
    pub fn new(token: String) -> Self {
        Self(token)
    }
}

#[derive(Clone)]
pub struct Clients {
    entries: Arc<Vec<(Token, ClientId)>>,
}

#[derive(Debug, thiserror::Error)]
pub enum ClientsError {
    #[error(transparent)]
    InvalidId(#[from] MalformedClientId),
    #[error("client id {0:?} is reserved: /counterparties/me names the caller")]
    ReservedId(String),
    #[error("client {0} is listed twice")]
    DuplicateId(String),
    #[error("the token of client {0} is shorter than 32 characters")]
    ShortToken(String),
    #[error("clients {0} and {1} share a token")]
    SharedToken(String, String),
}

impl Clients {
    // everyone the clients file lists, once no two share an id or a token
    pub fn listed(file: &ClientsFile) -> Result<Self, ClientsError> {
        let entries = file
            .clients()
            .iter()
            .map(|entry| {
                let token = Token::new(entry.token().to_owned());
                let client = ClientId::new(entry.id().to_owned());

                (token, client)
            })
            .collect();

        Self::new(entries)
    }

    pub fn new(entries: Vec<(Token, ClientId)>) -> Result<Self, ClientsError> {
        for (index, (token, client)) in entries.iter().enumerate() {
            let id = client.as_str();
            ClientId::parse(id)?;

            if id == "me" {
                return Err(ClientsError::ReservedId(id.to_string()));
            }

            if token.0.chars().count() < 32 {
                return Err(ClientsError::ShortToken(id.to_string()));
            }

            for (earlier_token, earlier_client) in &entries[..index] {
                if earlier_client == client {
                    return Err(ClientsError::DuplicateId(id.to_string()));
                }

                if earlier_token.0 == token.0 {
                    let earlier_id = earlier_client.as_str().to_string();
                    return Err(ClientsError::SharedToken(earlier_id, id.to_string()));
                }
            }
        }

        Ok(Self {
            entries: Arc::new(entries),
        })
    }

    pub fn find(&self, presented: &str) -> Option<&ClientId> {
        let mut found = None;
        for (token, client) in self.entries.iter() {
            if bool::from(token.0.as_bytes().ct_eq(presented.as_bytes())) {
                found = Some(client);
            }
        }

        found
    }
}

pub async fn authenticate(
    State(state): State<ApiState>,
    mut request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let Some(header) = request.headers().get(AUTHORIZATION) else {
        return Err(ApiError::new(
            ErrorCode::Unauthenticated,
            "no Authorization header: send `Authorization: Bearer <token>`".to_string(),
        ));
    };

    let bearer_token = header
        .to_str()
        .ok()
        .and_then(|value| value.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
        .map(|(_, token)| token.trim());
    let Some(presented) = bearer_token else {
        return Err(ApiError::new(
            ErrorCode::Unauthenticated,
            "the Authorization header is not `Bearer <token>`".to_string(),
        ));
    };

    let Some(client) = state.clients().find(presented) else {
        return Err(ApiError::new(
            ErrorCode::Unauthenticated,
            "unknown bearer token".to_string(),
        ));
    };

    Span::current().record("client", client.as_str());
    request.extensions_mut().insert(Caller(client.clone()));

    Ok(next.run(request).await)
}

// whoever the bearer token names: every client places orders, and takes those offered to it once registered
#[derive(Clone)]
pub struct Caller(ClientId);

impl Caller {
    pub fn id(&self) -> &ClientId {
        &self.0
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Caller {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, ApiError> {
        let Some(caller) = parts.extensions.get::<Caller>() else {
            unreachable!("{} is served without authentication", parts.uri.path());
        };

        Ok(caller.clone())
    }
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use axum::routing::{get, post};
    use broker_domain::client::ClientId;
    use http_body_util::BodyExt;
    use serde_json::{Value, json};
    use tower::ServiceExt;

    use super::{Caller, Clients, ClientsError, Token};
    use crate::router::layered;
    use crate::testing::probe_state;

    fn probe_router() -> Router {
        let clients = Clients::new(vec![(
            Token::new("john-token-00000000000000000000000".to_string()),
            ClientId::new("john".to_string()),
        )])
        .unwrap();

        let authenticated = Router::new()
            .route("/write", post(|_: Caller| async {}))
            .route("/read-only", get(|| async {}));
        let open = Router::new().route("/open", post(|| async {}));

        layered(authenticated, open, probe_state(clients))
    }

    async fn send(router: &Router, path: &str, authorization: Option<&str>) -> (StatusCode, Value) {
        let mut request = Request::post(path);
        if let Some(authorization) = authorization {
            request = request.header("Authorization", authorization);
        }

        let response = router.clone().oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);

        (status, body)
    }

    #[tokio::test]
    async fn the_token_is_checked_before_the_route() {
        let router = probe_router();
        let no_header = json!({
            "error": "unauthenticated",
            "message": "no Authorization header: send `Authorization: Bearer <token>`"
        });

        let missing = send(&router, "/write", None).await;
        let not_bearer = send(&router, "/write", Some("Basic am9objpkb2U=")).await;
        let unknown = send(&router, "/write", Some("Bearer unknown-token")).await;
        let unknown_route = send(&router, "/nowhere", None).await;
        let unknown_route_with_token = send(
            &router,
            "/nowhere",
            Some("Bearer john-token-00000000000000000000000"),
        )
        .await;
        let wrong_method = send(
            &router,
            "/read-only",
            Some("Bearer john-token-00000000000000000000000"),
        )
        .await;
        let open_route = send(&router, "/open", None).await;
        let known = send(
            &router,
            "/write",
            Some("bearer john-token-00000000000000000000000"),
        )
        .await;

        assert_eq!(
            [
                missing,
                not_bearer,
                unknown,
                unknown_route,
                unknown_route_with_token,
                wrong_method,
                open_route,
                known
            ],
            [
                (StatusCode::UNAUTHORIZED, no_header.clone()),
                (
                    StatusCode::UNAUTHORIZED,
                    json!({
                        "error": "unauthenticated",
                        "message": "the Authorization header is not `Bearer <token>`"
                    })
                ),
                (
                    StatusCode::UNAUTHORIZED,
                    json!({ "error": "unauthenticated", "message": "unknown bearer token" })
                ),
                (StatusCode::UNAUTHORIZED, no_header),
                (
                    StatusCode::NOT_FOUND,
                    json!({ "error": "not_found", "message": "no route for POST /nowhere" })
                ),
                (
                    StatusCode::NOT_FOUND,
                    json!({ "error": "not_found", "message": "no route for POST /read-only" })
                ),
                (StatusCode::OK, Value::Null),
                (StatusCode::OK, Value::Null),
            ]
        );
    }

    #[test]
    fn clients_that_could_be_mistaken_for_each_other_are_refused() {
        let john = ClientId::new("john".to_string());
        let jane = ClientId::new("jane".to_string());

        let same_id = Clients::new(vec![
            (
                Token::new("first-token-00000000000000000000000".to_string()),
                john.clone(),
            ),
            (
                Token::new("second-token-0000000000000000000000".to_string()),
                john.clone(),
            ),
        ]);
        let same_token = Clients::new(vec![
            (
                Token::new("shared-token-0000000000000000000000".to_string()),
                john.clone(),
            ),
            (
                Token::new("shared-token-0000000000000000000000".to_string()),
                jane.clone(),
            ),
        ]);
        let short_token = Clients::new(vec![(Token::new("short".to_string()), jane)]);
        let named_me = Clients::new(vec![(
            Token::new("me-token-0000000000000000000000000".to_string()),
            ClientId::new("me".to_string()),
        )]);

        let errors = [same_id, same_token, short_token, named_me]
            .map(|clients| clients.err().map(|error| error.to_string()));
        assert_eq!(
            errors,
            [
                Some(ClientsError::DuplicateId("john".to_string()).to_string()),
                Some("clients john and jane share a token".to_string()),
                Some("the token of client jane is shorter than 32 characters".to_string()),
                Some(
                    "client id \"me\" is reserved: /counterparties/me names the caller".to_string()
                ),
            ]
        );
    }
}
