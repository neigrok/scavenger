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

pub fn status(connection: &Connection, seq: Seq) -> Markup {
    html! {
        p.status {
            span { "as " b { (connection.client()) } }
            span { (connection.broker()) }
            span { "seq " (seq.value()) }
        }
    }
}

impl IntoResponse for BrokerError {
    fn into_response(self) -> Response {
        let (status, heading) = match &self {
            BrokerError::Unreachable { .. } => {
                (StatusCode::BAD_GATEWAY, "The broker can't be reached")
            }
            BrokerError::TokenRefused { .. } => {
                (StatusCode::BAD_GATEWAY, "The broker refuses the UI's token")
            }
            BrokerError::Refused { status, .. } => (
                StatusCode::from_u16(*status).unwrap_or(StatusCode::BAD_GATEWAY),
                "The broker refused",
            ),
            BrokerError::Unreadable { .. } => {
                (StatusCode::BAD_GATEWAY, "The broker's answer can't be read")
            }
        };

        let body = html! {
            section.trouble {
                h1 { (heading) }
                p { (self.to_string()) }
            }
        };

        (status, page(heading, html! {}, body)).into_response()
    }
}
