use axum::extract::{Form, FromRequest, FromRequestParts, Path, Query, Request, State};
use axum::http::StatusCode;
use axum::http::header::{HOST, ORIGIN};
use axum::http::request::Parts;
use axum::middleware::Next;
use axum::response::Response;
use counterparty::placing::findings::FindingFilter;
use counterparty::placing::ids::{ClientId, InvalidClientId, LogId, OrderId, ScheduleId, Seq};
use counterparty::placing::log::EventType;
use counterparty::placing::orders::{OrderFilter, OrderState};
use counterparty::placing::schedules::{ScheduleFilter, ScheduleState};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use uuid::Uuid;

use crate::forms::answer_kind::AnswerKind;
use crate::ui::UiState;
use crate::views::log::EventFilter;
use crate::views::trouble::trouble;

pub struct QueryIn<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequestParts<S> for QueryIn<T> {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Response> {
        match Query::<T>::from_request_parts(parts, state).await {
            Ok(Query(value)) => Ok(Self(value)),
            Err(rejection) => Err(trouble(
                StatusCode::BAD_REQUEST,
                "This address can't be read",
                &rejection.body_text(),
            )),
        }
    }
}

pub struct LiveResume {
    pub since: Seq,
    pub log_id: Option<LogId>,
}

#[derive(Deserialize)]
pub struct LiveResumeIn {
    since: Option<u64>,
    log: Option<String>,
}

impl<S: Send + Sync> FromRequestParts<S> for LiveResume {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Response> {
        let QueryIn(query) = QueryIn::<LiveResumeIn>::from_request_parts(parts, state).await?;
        let last_event_id = parts
            .headers
            .get("last-event-id")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<u64>().ok());

        let Some(since) = last_event_id.or(query.since) else {
            let detail = "a live page names the seq it was drawn at, as since";
            return Err(trouble(
                StatusCode::BAD_REQUEST,
                "This address can't be read",
                detail,
            ));
        };
        Ok(Self {
            since: Seq::new(since),
            log_id: query.log.map(LogId::new),
        })
    }
}

pub struct FormIn<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for FormIn<T> {
    type Rejection = Response;

    async fn from_request(request: Request, state: &S) -> Result<Self, Response> {
        match Form::<T>::from_request(request, state).await {
            Ok(Form(value)) => Ok(Self(value)),
            Err(rejection) => Err(trouble(
                rejection.status(),
                "This form can't be read",
                &rejection.body_text(),
            )),
        }
    }
}

pub async fn refuse_unknown_hosts(
    State(state): State<UiState>,
    request: Request,
    next: Next,
) -> Response {
    let host = request.headers().get(HOST).and_then(|value| value.to_str().ok());
    let origins = state.origins();
    let heading = "The UI isn't served at this address";

    match host {
        Some(host) if origins.admits_host(host) => next.run(request).await,
        Some(host) => {
            let detail = format!(
                "{host} isn't one of its origins, which UI_ORIGINS lists: {}",
                origins.listed()
            );
            trouble(StatusCode::MISDIRECTED_REQUEST, heading, &detail)
        }
        None => {
            let detail = format!(
                "the request names no host; its origins are {}",
                origins.listed()
            );
            trouble(StatusCode::MISDIRECTED_REQUEST, heading, &detail)
        }
    }
}

pub struct SameOrigin;

impl FromRequestParts<UiState> for SameOrigin {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &UiState) -> Result<Self, Response> {
        let origin = parts.headers.get(ORIGIN).and_then(|value| value.to_str().ok());
        let origins = state.origins();
        let heading = "This form didn't come from the UI's own pages";

        match origin {
            Some(origin) if origins.admits_origin(origin) => Ok(SameOrigin),
            Some(origin) => {
                let detail = format!(
                    "it was sent from {origin}, and the UI is at {}",
                    origins.listed()
                );
                Err(trouble(StatusCode::FORBIDDEN, heading, &detail))
            }
            None => Err(trouble(
                StatusCode::FORBIDDEN,
                heading,
                "it carries no Origin",
            )),
        }
    }
}

pub struct OrderPath(pub OrderId);

impl<S: Send + Sync> FromRequestParts<S> for OrderPath {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Response> {
        let PathIn(id) = PathIn::<String>::from_request_parts(parts, state).await?;

        match Uuid::parse_str(&id) {
            Ok(id) => Ok(Self(OrderId::new(id))),
            Err(_) => {
                let detail = format!("{id:?} isn't an order id");
                Err(trouble(StatusCode::NOT_FOUND, "No such order", &detail))
            }
        }
    }
}

pub struct SchedulePath(pub ScheduleId);

impl<S: Send + Sync> FromRequestParts<S> for SchedulePath {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Response> {
        let PathIn(id) = PathIn::<String>::from_request_parts(parts, state).await?;

        match Uuid::parse_str(&id) {
            Ok(id) => Ok(Self(ScheduleId::new(id))),
            Err(_) => {
                let detail = format!("{id:?} isn't a schedule id");
                Err(trouble(StatusCode::NOT_FOUND, "No such schedule", &detail))
            }
        }
    }
}

pub struct PathIn<T>(pub T);

impl<T: DeserializeOwned + Send, S: Send + Sync> FromRequestParts<S> for PathIn<T> {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Response> {
        match Path::<T>::from_request_parts(parts, state).await {
            Ok(Path(value)) => Ok(Self(value)),
            Err(rejection) => Err(trouble(
                StatusCode::BAD_REQUEST,
                "This address can't be read",
                &rejection.body_text(),
            )),
        }
    }
}

#[derive(Deserialize)]
pub struct FindingsQueryIn {
    pub order: Option<String>,
    pub series: Option<String>,
    pub counterparty: Option<String>,
    #[serde(rename = "ref")]
    pub reference: Option<String>,
    pub upto: Option<u64>,
}

#[derive(Debug, thiserror::Error)]
pub enum FilterError {
    #[error("Order: {0:?} isn't an order id")]
    Order(String),
    #[error("Series: {0:?} isn't a schedule id")]
    Series(String),
    #[error("State: {0:?} isn't active, expired or cancelled")]
    OrderState(String),
    #[error("State: {0:?} isn't running, paused or ended")]
    ScheduleState(String),
    #[error("Type: {0:?} isn't a type of event the log holds")]
    EventType(String),
    #[error("Counterparty: {0}")]
    Counterparty(InvalidClientId),
    #[error("Owner: {0}")]
    Owner(InvalidClientId),
}

impl FindingsQueryIn {
    pub fn filter(&self) -> Result<FindingFilter, FilterError> {
        let typed = |value: &Option<String>| value.clone().filter(|value| !value.is_empty());

        let order = match typed(&self.order) {
            Some(order) => match Uuid::parse_str(&order) {
                Ok(order) => Some(OrderId::new(order)),
                Err(_) => return Err(FilterError::Order(order)),
            },
            None => None,
        };
        let series = match typed(&self.series) {
            Some(series) => match Uuid::parse_str(&series) {
                Ok(series) => Some(ScheduleId::new(series)),
                Err(_) => return Err(FilterError::Series(series)),
            },
            None => None,
        };

        let counterparty = typed(&self.counterparty)
            .map(ClientId::typed)
            .transpose()
            .map_err(FilterError::Counterparty)?;

        Ok(FindingFilter::new(
            order,
            series,
            counterparty,
            typed(&self.reference),
        ))
    }
}

// what a new order or schedule starts from: /orders/new?answer=report
#[derive(Deserialize)]
pub struct NewFormQueryIn {
    pub answer: Option<String>,
}

#[derive(Debug, thiserror::Error)]
#[error("Answer: {0:?} isn't items, market, report or research")]
pub struct UnknownAnswer(String);

impl NewFormQueryIn {
    // things on offer when none is asked, as an order without one is
    pub fn kind(&self) -> Result<AnswerKind, UnknownAnswer> {
        let Some(answer) = self.answer.as_deref().filter(|answer| !answer.is_empty()) else {
            return Ok(AnswerKind::Items);
        };

        AnswerKind::parsed(answer).ok_or_else(|| UnknownAnswer(answer.to_owned()))
    }
}

#[derive(Deserialize)]
pub struct OrdersQueryIn {
    pub state: Option<String>,
    pub owner: Option<String>,
    pub series: Option<String>,
    pub upto: Option<u64>,
}

impl OrdersQueryIn {
    pub fn filter(&self) -> Result<OrderFilter, FilterError> {
        let typed = |value: &Option<String>| value.clone().filter(|value| !value.is_empty());

        let state = match typed(&self.state) {
            Some(state) => match OrderState::parsed(&state) {
                Some(state) => Some(state),
                None => return Err(FilterError::OrderState(state)),
            },
            None => None,
        };
        let series = match typed(&self.series) {
            Some(series) => match Uuid::parse_str(&series) {
                Ok(series) => Some(ScheduleId::new(series)),
                Err(_) => return Err(FilterError::Series(series)),
            },
            None => None,
        };

        let owner =
            typed(&self.owner).map(ClientId::typed).transpose().map_err(FilterError::Owner)?;

        Ok(OrderFilter::new(state, owner, series))
    }
}

#[derive(Deserialize)]
pub struct SchedulesQueryIn {
    pub state: Option<String>,
    pub owner: Option<String>,
    pub upto: Option<u64>,
}

impl SchedulesQueryIn {
    pub fn filter(&self) -> Result<ScheduleFilter, FilterError> {
        let typed = |value: &Option<String>| value.clone().filter(|value| !value.is_empty());

        let state = match typed(&self.state) {
            Some(state) => match ScheduleState::parsed(&state) {
                Some(state) => Some(state),
                None => return Err(FilterError::ScheduleState(state)),
            },
            None => None,
        };

        let owner =
            typed(&self.owner).map(ClientId::typed).transpose().map_err(FilterError::Owner)?;

        Ok(ScheduleFilter::new(state, owner))
    }
}

#[derive(Deserialize)]
pub struct LogQueryIn {
    #[serde(rename = "type")]
    pub event_type: Option<String>,
    pub upto: Option<u64>,
}

impl LogQueryIn {
    pub fn filter(&self) -> Result<EventFilter, FilterError> {
        let typed = |value: &Option<String>| value.clone().filter(|value| !value.is_empty());

        let event_type = match typed(&self.event_type) {
            Some(name) => match EventType::parsed(&name) {
                Some(event_type) => Some(event_type),
                None => return Err(FilterError::EventType(name)),
            },
            None => None,
        };

        Ok(EventFilter::new(event_type))
    }
}

#[derive(Deserialize)]
pub struct PageQueryIn {
    pub upto: Option<u64>,
}
