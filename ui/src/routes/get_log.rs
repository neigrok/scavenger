use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use counterparty::placing::log::{EventType, LoggedEvent};
use maud::{Markup, html};

use crate::actions::read_log::{ReadLog, ReadLogError};
use crate::newest_first::{NewerPage, NewestFirst};
use crate::routes::inputs::{LogQueryIn, QueryIn};
use crate::ui::UiState;
use crate::views::layout::{connection_status, page, read_status};
use crate::views::links::{ListLink, live_log_link};
use crate::views::log::log_row;
use crate::views::trouble::{BrokerTrouble, trouble};

pub async fn get_log(
    State(state): State<UiState>,
    QueryIn(query): QueryIn<LogQueryIn>,
) -> Result<Response, ReadLogError> {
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
    let follower_started = state.log().cursor().is_some();

    let end = broker.log_end().await?;
    let newest_first = NewestFirst::new(query.upto, end.after().value(), 100);
    let events = match newest_first.window() {
        Some(window) => ReadLog::new(broker).run(&end, window).await?,
        None => Vec::new(),
    };

    let shown: Vec<&LoggedEvent> = events.iter().filter(|event| filter.admits(event)).collect();
    let live = (follower_started && newest_first.is_newest()).then(|| live_log_link(&filter, &end));
    let count = html! {
        p.count {
            @match newest_first.window() {
                Some(window) => {
                    "Events " (window.offset() + 1) "–" (window.offset() + window.limit())
                    " of " (newest_first.total()) ", newest at the bottom"
                    @if let Some(event_type) = filter.event_type() {
                        "; " (shown.len()) " of them " code { (event_type.name()) }
                    }
                }
                None => "The log is empty.",
            }
        }
    };
    let list = ListLink::log(&filter);
    let body = html! {
        (log_head(&query, count, filter.event_type().is_some()))
        @if newest_first.is_newest() {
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
            @match newest_first.newer() {
                Some(NewerPage::Newest) => a.newer href=(list.page(None)) { "Latest ↓" },
                Some(NewerPage::Upto(upto)) => a.newer href=(list.page(Some(upto))) { "Later ↓" },
                None => {}
            }
            @if let Some(older) = newest_first.older() {
                a.older href=(list.page(Some(older))) { "↑ Earlier" }
            }
        }
    };

    let status = read_status(broker.connection(), end.after());
    Ok(page("Log", status, body).into_response())
}

impl IntoResponse for ReadLogError {
    fn into_response(self) -> Response {
        let detail = self.to_string();

        match self {
            ReadLogError::Broker(error) => BrokerTrouble::from(error).into_response(),
            ReadLogError::Stalled { .. } => trouble(
                StatusCode::BAD_GATEWAY,
                "The broker's log can't be read",
                &detail,
            ),
        }
    }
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
