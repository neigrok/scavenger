use axum::extract::{FromRequestParts, Path, Query};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::Response;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use uuid::Uuid;

use crate::broker::findings::FindingFilter;
use crate::broker::ids::{ClientId, OrderId, ScheduleId};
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
    pub finder: Option<String>,
    #[serde(rename = "ref")]
    pub reference: Option<String>,
    pub upto: Option<u64>,
    pub since: Option<u64>,
}

#[derive(Debug, thiserror::Error)]
pub enum FilterError {
    #[error("Order: {0:?} isn't an order id")]
    Order(String),
    #[error("Series: {0:?} isn't a schedule id")]
    Series(String),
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

        Ok(FindingFilter::new(
            order,
            series,
            typed(&self.finder).map(ClientId::new),
            typed(&self.reference),
        ))
    }
}
