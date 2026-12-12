use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use maud::html;

use crate::broker::port::BrokerError;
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

impl IntoResponse for BrokerError {
    fn into_response(self) -> Response {
        let detail = self.to_string();

        match self {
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
                trouble(StatusCode::BAD_GATEWAY, "The broker refused", &detail)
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
