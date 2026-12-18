use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use counterparty::placing::port::BrokerError;
use maud::{Markup, html};

use crate::views::layout::page;

pub fn trouble(status: StatusCode, heading: &str, detail: &str) -> Response {
    let body = html! {
        section.trouble {
            h1 { (heading) }
            p { (detail) }
        }
    };

    (status, page(heading, html! {}, body)).into_response()
}

pub fn failure_status(error: &BrokerError) -> StatusCode {
    match error {
        BrokerError::Refused { status, .. } => match *status {
            StatusCode::NOT_FOUND
            | StatusCode::CONFLICT
            | StatusCode::PAYLOAD_TOO_LARGE
            | StatusCode::UNPROCESSABLE_ENTITY => *status,
            _ => StatusCode::BAD_GATEWAY,
        },
        BrokerError::Unreachable { .. }
        | BrokerError::TokenRefused { .. }
        | BrokerError::CursorUnknown { .. }
        | BrokerError::Unreadable { .. } => StatusCode::BAD_GATEWAY,
    }
}

pub fn failure_note(error: &BrokerError) -> Markup {
    match error {
        BrokerError::Refused { code, message, .. } => {
            html! { p.problem { code { (code) } " " (message) } }
        }
        BrokerError::Unreachable { .. }
        | BrokerError::TokenRefused { .. }
        | BrokerError::CursorUnknown { .. }
        | BrokerError::Unreadable { .. } => html! { p.problem { (error.to_string()) } },
    }
}

// a broker's failure as the page that tells of it
pub struct BrokerTrouble(BrokerError);

impl From<BrokerError> for BrokerTrouble {
    fn from(error: BrokerError) -> Self {
        Self(error)
    }
}

impl IntoResponse for BrokerTrouble {
    fn into_response(self) -> Response {
        let error = self.0;
        let detail = error.to_string();

        match error {
            BrokerError::Unreachable { .. } => trouble(
                StatusCode::BAD_GATEWAY,
                "The broker can't be reached",
                &detail,
            ),
            BrokerError::TokenRefused { .. } => trouble(
                StatusCode::BAD_GATEWAY,
                "The broker refuses the UI's token",
                &detail,
            ),
            BrokerError::Refused {
                status: StatusCode::NOT_FOUND,
                ..
            } => trouble(StatusCode::NOT_FOUND, "Not found", &detail),
            BrokerError::Refused { .. } => {
                trouble(failure_status(&error), "The broker refused", &detail)
            }
            BrokerError::CursorUnknown { .. } => trouble(
                StatusCode::BAD_GATEWAY,
                "The broker's log isn't the one the UI was reading",
                &detail,
            ),
            BrokerError::Unreadable { .. } => trouble(
                StatusCode::BAD_GATEWAY,
                "The broker's answer can't be read",
                &detail,
            ),
        }
    }
}
