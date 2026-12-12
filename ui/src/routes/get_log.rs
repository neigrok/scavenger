use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use maud::{Markup, html};

use crate::actions::read_log::ReadLog;
use crate::broker::ids::Seq;
use crate::broker::log::{EventType, LoggedEvent};
use crate::broker::port::BrokerError;
use crate::routes::inputs::{LogQueryIn, QueryIn};
use crate::ui::UiState;
use crate::views::layout::{connection_status, page, read_status};
use crate::views::links::{ListLink, live_log_link};
use crate::views::log::log_row;

pub async fn get_log(
    State(state): State<UiState>,
    QueryIn(query): QueryIn<LogQueryIn>,
) -> Result<Response, BrokerError> {
    let filter = match query.filter() {
        Ok(filter) => filter,
        Err(error) => {
            let note = html! { p.problem { (error.to_string()) } };
            let body = log_head(&query, note, true);
            let status = connection_status(state.broker().connection());
            return Ok((StatusCode::BAD_REQUEST, page("Log", status, body)).into_response());
        }
    };
    let broker = state.broker();

    let stretch = ReadLog::new(broker).run(query.upto.map(Seq::new), 100).await?;

    let shown: Vec<&LoggedEvent> =
        stretch.events().iter().filter(|event| filter.admits(event)).collect();
    let live = stretch.is_latest().then(|| live_log_link(&filter, stretch.end()));
    let count = html! {
        p.count {
            @if stretch.upto().value() == 0 {
                "The log is empty."
            } @else {
                "Events " (stretch.after().value() + 1) "–" (stretch.upto().value())
                " of " (stretch.end().after().value()) ", newest at the bottom"
                @if let Some(event_type) = filter.event_type() {
                    "; " (shown.len()) " of them " code { (event_type.name()) }
                }
            }
        }
    };
    let list = ListLink::log(&filter);
    let body = html! {
        (log_head(&query, count, filter.event_type().is_some()))
        @if stretch.is_latest() {
            p.missed hidden {
                "This page missed a stretch of the log. "
                a href=(list.page(None)) { "Reload" }
            }
        }
        table.log {
            thead {
                tr {
                    th { "Seq" }
                    th { "Written" }
                    th { "Type" }
                    th { "What" }
                }
            }
            tbody data-live=[live] data-live-insert="beforeend" {
                @for event in &shown {
                    (log_row(event))
                }
            }
        }
        nav.pager {
            @if !stretch.is_latest() {
                a.newer href=(list.page(None)) { "Latest ↓" }
            }
            @if let Some(earlier) = stretch.earlier() {
                a.older href=(list.page(Some(earlier.value()))) { "↑ Earlier" }
            }
        }
    };

    let status = read_status(broker.connection(), stretch.end().after());
    Ok(page("Log", status, body).into_response())
}

fn log_head(query: &LogQueryIn, note: Markup, filtered: bool) -> Markup {
    html! {
        section.list-head {
            h1 { "Log" }
            (note)
            form.filters method="get" action="/log" {
                label {
                    "Type"
                    select name="type" {
                        option value="" { "any" }
                        @for event_type in EventType::all() {
                            option value=(event_type.name()) selected[query.event_type.as_deref() == Some(event_type.name())] {
                                (event_type.name())
                            }
                        }
                    }
                }
                button type="submit" { "Filter" }
                @if filtered {
                    a href="/log" { "Clear" }
                }
            }
        }
    }
}
