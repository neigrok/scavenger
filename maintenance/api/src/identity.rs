use std::sync::Arc;

use axum::extract::{FromRequestParts, Request, State};
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use axum::middleware::Next;
use axum::response::Response;
use clients::clients_file::ClientsFile;
use maintenance_domain::ids::ClientId;
use subtle::ConstantTimeEq;

use crate::api_error::{ApiError, ErrorCode};
use crate::router::ApiState;

// the services the clients file lists, each known by its token, the same it shows the broker
#[derive(Clone)]
pub struct Clients {
    entries: Arc<Vec<(String, ClientId)>>,
}

impl Clients {
    pub fn new(file: &ClientsFile) -> Self {
        let entries = file
            .clients()
            .iter()
            .map(|entry| (entry.token().to_owned(), ClientId::new(entry.id())));

        Self {
            entries: Arc::new(entries.collect()),
        }
    }

    // compared in constant time, so the time it takes tells nothing of a token
    pub fn find(&self, token: &str) -> Option<&ClientId> {
        let matching = self
            .entries
            .iter()
            .find(|(known, _)| bool::from(known.as_bytes().ct_eq(token.as_bytes())));

        matching.map(|(_, client)| client)
    }
}

// the client calling, as its token says
#[derive(Clone)]
pub struct Caller(ClientId);

impl Caller {
    pub fn client(&self) -> &ClientId {
        &self.0
    }
}

pub async fn authenticate(
    State(state): State<ApiState>,
    mut request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let header = request.headers().get(AUTHORIZATION).and_then(|value| value.to_str().ok());
    let Some(token) = header.and_then(|value| value.strip_prefix("Bearer ")) else {
        return Err(ApiError::new(
            ErrorCode::Unauthenticated,
            "the request has no \"Authorization: Bearer <token>\"".to_owned(),
        ));
    };
    let Some(client) = state.clients().find(token).cloned() else {
        return Err(ApiError::new(
            ErrorCode::Unauthenticated,
            "the token is no client's in the clients file".to_owned(),
        ));
    };

    request.extensions_mut().insert(Caller(client));

    Ok(next.run(request).await)
}

impl<S: Send + Sync> FromRequestParts<S> for Caller {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, ApiError> {
        let caller = parts.extensions.get::<Caller>().cloned();

        caller.ok_or_else(|| {
            ApiError::new(
                ErrorCode::Internal,
                "a route was reached unauthenticated".to_owned(),
            )
        })
    }
}
