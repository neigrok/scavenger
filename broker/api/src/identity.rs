use std::sync::Arc;

use axum::extract::{FromRequestParts, Request, State};
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use axum::middleware::Next;
use axum::response::Response;
use broker_domain::client::{Client, ClientId, MalformedClientId, Role};
use clients::clients_file::{self, ClientsFile};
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
    entries: Arc<Vec<(Token, Client)>>,
}

#[derive(Debug, thiserror::Error)]
pub enum ClientsError {
    #[error(transparent)]
    InvalidId(#[from] MalformedClientId),
    #[error("client id {0:?} is reserved: /finders/me names the caller")]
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
                let role = match entry.role() {
                    clients_file::Role::Seeker => Role::Seeker,
                    clients_file::Role::Finder => Role::Finder,
                };
                let client = Client::new(ClientId::new(entry.id().to_owned()), role);

                (Token::new(entry.token().to_owned()), client)
            })
            .collect();

        Self::new(entries)
    }

    pub fn new(entries: Vec<(Token, Client)>) -> Result<Self, ClientsError> {
        for (index, (token, client)) in entries.iter().enumerate() {
            let id = client.id().as_str();
            ClientId::parse(id)?;

            if id == "me" {
                return Err(ClientsError::ReservedId(id.to_string()));
            }

            if token.0.chars().count() < 32 {
                return Err(ClientsError::ShortToken(id.to_string()));
            }

            for (earlier_token, earlier_client) in &entries[..index] {
                if earlier_client.id() == client.id() {
                    return Err(ClientsError::DuplicateId(id.to_string()));
                }

                if earlier_token.0 == token.0 {
                    let earlier_id = earlier_client.id().as_str().to_string();
                    return Err(ClientsError::SharedToken(earlier_id, id.to_string()));
                }
            }
        }

        Ok(Self {
            entries: Arc::new(entries),
        })
    }

    pub fn find(&self, presented: &str) -> Option<&Client> {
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

    Span::current().record("client", client.id().as_str());
    request.extensions_mut().insert(Caller(client.clone()));

    Ok(next.run(request).await)
}

#[derive(Clone)]
pub struct Caller(Client);

impl Caller {
    pub fn client(&self) -> &Client {
        &self.0
    }

    pub fn with_role(self, role: Role) -> Result<Client, ApiError> {
        if self.0.role() != role {
            return Err(ApiError::new(
                ErrorCode::WrongRole,
                format!(
                    "{} is a {}; only a {} can make this request",
                    self.0.id().as_str(),
                    self.0.role().as_str(),
                    role.as_str()
                ),
            ));
        }

        Ok(self.0)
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

pub struct SeekerCaller(Client);

impl SeekerCaller {
    pub fn client(&self) -> &Client {
        &self.0
    }
}

impl<S: Send + Sync> FromRequestParts<S> for SeekerCaller {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        let caller = Caller::from_request_parts(parts, state).await?;
        let client = caller.with_role(Role::Seeker)?;

        Ok(Self(client))
    }
}

pub struct FinderCaller(Client);

impl FinderCaller {
    pub fn client(&self) -> &Client {
        &self.0
    }
}

impl<S: Send + Sync> FromRequestParts<S> for FinderCaller {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        let caller = Caller::from_request_parts(parts, state).await?;
        let client = caller.with_role(Role::Finder)?;

        Ok(Self(client))
    }
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use axum::routing::{get, post};
    use broker_domain::client::{Client, ClientId, Role};
    use http_body_util::BodyExt;
    use serde_json::{Value, json};
    use tower::ServiceExt;

    use super::{Clients, ClientsError, FinderCaller, SeekerCaller, Token};
    use crate::router::layered;
    use crate::testing::probe_state;

    fn probe_router() -> Router {
        let clients = Clients::new(vec![
            (
                Token::new("seeker-token-0000000000000000000000".to_string()),
                Client::new(ClientId::new("john-seeker".to_string()), Role::Seeker),
            ),
            (
                Token::new("finder-token-0000000000000000000000".to_string()),
                Client::new(ClientId::new("jane-finder".to_string()), Role::Finder),
            ),
        ])
        .unwrap();

        let authenticated = Router::new()
            .route("/seekers-only", post(|_: SeekerCaller| async {}))
            .route("/finders-only", post(|_: FinderCaller| async {}))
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

        let missing = send(&router, "/seekers-only", None).await;
        let not_bearer = send(&router, "/seekers-only", Some("Basic am9objpkb2U=")).await;
        let unknown = send(&router, "/seekers-only", Some("Bearer unknown-token")).await;
        let unknown_route = send(&router, "/nowhere", None).await;
        let unknown_route_with_token = send(
            &router,
            "/nowhere",
            Some("Bearer seeker-token-0000000000000000000000"),
        )
        .await;
        let wrong_method = send(
            &router,
            "/read-only",
            Some("Bearer seeker-token-0000000000000000000000"),
        )
        .await;
        let open_route = send(&router, "/open", None).await;

        assert_eq!(
            [
                missing,
                not_bearer,
                unknown,
                unknown_route,
                unknown_route_with_token,
                wrong_method,
                open_route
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
            ]
        );
    }

    #[tokio::test]
    async fn each_role_is_kept_to_its_own_requests() {
        let router = probe_router();
        let seeker = Some("Bearer seeker-token-0000000000000000000000");
        let finder = Some("bearer finder-token-0000000000000000000000");

        let seeker_as_seeker = send(&router, "/seekers-only", seeker).await;
        let finder_as_seeker = send(&router, "/seekers-only", finder).await;
        let seeker_as_finder = send(&router, "/finders-only", seeker).await;
        let finder_as_finder = send(&router, "/finders-only", finder).await;

        assert_eq!(
            [
                seeker_as_seeker,
                finder_as_seeker,
                seeker_as_finder,
                finder_as_finder
            ],
            [
                (StatusCode::OK, Value::Null),
                (
                    StatusCode::FORBIDDEN,
                    json!({
                        "error": "wrong_role",
                        "message": "jane-finder is a finder; only a seeker can make this request"
                    })
                ),
                (
                    StatusCode::FORBIDDEN,
                    json!({
                        "error": "wrong_role",
                        "message": "john-seeker is a seeker; only a finder can make this request"
                    })
                ),
                (StatusCode::OK, Value::Null),
            ]
        );
    }

    #[test]
    fn clients_that_could_be_mistaken_for_each_other_are_refused() {
        let seeker = Client::new(ClientId::new("john-seeker".to_string()), Role::Seeker);
        let finder = Client::new(ClientId::new("jane-finder".to_string()), Role::Finder);

        let same_id = Clients::new(vec![
            (
                Token::new("first-token-00000000000000000000000".to_string()),
                seeker.clone(),
            ),
            (
                Token::new("second-token-0000000000000000000000".to_string()),
                seeker.clone(),
            ),
        ]);
        let same_token = Clients::new(vec![
            (
                Token::new("shared-token-0000000000000000000000".to_string()),
                seeker.clone(),
            ),
            (
                Token::new("shared-token-0000000000000000000000".to_string()),
                finder.clone(),
            ),
        ]);
        let short_token = Clients::new(vec![(Token::new("short".to_string()), finder)]);
        let named_me = Clients::new(vec![(
            Token::new("me-token-0000000000000000000000000".to_string()),
            Client::new(ClientId::new("me".to_string()), Role::Finder),
        )]);

        let errors = [same_id, same_token, short_token, named_me]
            .map(|clients| clients.err().map(|error| error.to_string()));
        assert_eq!(
            errors,
            [
                Some(ClientsError::DuplicateId("john-seeker".to_string()).to_string()),
                Some("clients john-seeker and jane-finder share a token".to_string()),
                Some("the token of client jane-finder is shorter than 32 characters".to_string()),
                Some("client id \"me\" is reserved: /finders/me names the caller".to_string()),
            ]
        );
    }
}
