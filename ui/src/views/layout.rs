use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use maud::{DOCTYPE, Markup, html};

use crate::broker::{BrokerError, Connection, Seq};

pub fn page(title: &str, status: Markup, body: Markup) -> Markup {
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { (title) " · scavenger" }
                link rel="stylesheet" href="/assets/ui.css";
            }
            body {
                header.masthead {
                    a.brand href="/" { "scavenger" }
                    nav {
                        a href="/" { "Findings" }
                        a href="/orders" { "Orders" }
                        a href="/schedules" { "Schedules" }
                        a href="/log" { "Log" }
                    }
                    (status)
                }
                main { (body) }
            }
        }
    }
}

pub fn read_status(connection: &Connection, seq: Seq) -> Markup {
    html! {
        p.status {
            span { "as " b { (connection.client().as_str()) } }
            span { (connection.broker()) }
            span { "seq " (seq.value()) }
        }
    }
}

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
            BrokerError::Unreadable { .. } => trouble(
                StatusCode::BAD_GATEWAY,
                "The broker's answer can't be read",
                &detail,
            ),
        }
    }
}
