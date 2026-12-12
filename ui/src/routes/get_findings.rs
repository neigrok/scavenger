use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use maud::{Markup, html};

use crate::broker::port::{BrokerError, Window};
use crate::newest_first::{NewerPage, NewestFirst};
use crate::routes::inputs::{FindingsQueryIn, QueryIn};
use crate::ui::UiState;
use crate::views::finding_card::finding_card;
use crate::views::layout::{page, read_status};
use crate::views::links::{findings_link, live_findings_link};

pub async fn get_findings(
    State(state): State<UiState>,
    QueryIn(query): QueryIn<FindingsQueryIn>,
) -> Result<Response, BrokerError> {
    let filter = match query.filter() {
        Ok(filter) => filter,
        Err(error) => {
            let note = html! { p.problem { (error.to_string()) } };
            let body = findings_head(&query, note, true);
            return Ok((StatusCode::BAD_REQUEST, page("Findings", html! {}, body)).into_response());
        }
    };
    let broker = state.broker();

    let counted = broker.findings(&filter, Window::new(0, 1)).await?;
    let newest_first = NewestFirst::new(query.upto, counted.total(), 20);
    let findings = match newest_first.window() {
        Some(window) => broker.findings(&filter, window).await?.into_items(),
        None => Vec::new(),
    };

    let count = html! {
        p.count {
            @match newest_first.shown() {
                Some(shown) if shown.start() == shown.end() => {
                    (shown.start()) " of " (counted.total())
                }
                Some(shown) => {
                    (shown.start()) "–" (shown.end()) " of " (counted.total()) ", newest first"
                }
                None if filter.is_empty() => "No findings yet.",
                None => "No findings match.",
            }
        }
    };
    let body = html! {
        (findings_head(&query, count, !filter.is_empty()))
        @if newest_first.is_newest() {
            p.missed hidden {
                "This page missed a stretch of the log. "
                a href=(findings_link(&filter, None)) { "Reload" }
            }
        }
        section.cards data-live=[newest_first.is_newest().then(|| live_findings_link(&filter, counted.events_seq()))] {
            @for finding in findings.iter().rev() {
                (finding_card(finding))
            }
        }
        nav.pager {
            @match newest_first.newer() {
                Some(NewerPage::Newest) => a.newer href=(findings_link(&filter, None)) { "← Newest" },
                Some(NewerPage::Upto(upto)) => a.newer href=(findings_link(&filter, Some(upto))) { "← Newer" },
                None => {}
            }
            @if let Some(older) = newest_first.older() {
                a.older href=(findings_link(&filter, Some(older))) { "Older →" }
            }
        }
    };

    let status = read_status(broker.connection(), counted.events_seq());
    Ok(page("Findings", status, body).into_response())
}

fn findings_head(query: &FindingsQueryIn, note: Markup, filtered: bool) -> Markup {
    html! {
        section.findings-head {
            h1 { "Findings" }
            (note)
            form.filters method="get" action="/" {
                label { "Order" input name="order" value=[query.order.as_deref()]; }
                label { "Series" input name="series" value=[query.series.as_deref()]; }
                label { "Finder" input name="finder" value=[query.finder.as_deref()]; }
                label { "Ref" input name="ref" value=[query.reference.as_deref()]; }
                button type="submit" { "Filter" }
                @if filtered {
                    a href="/" { "Clear" }
                }
            }
        }
    }
}
