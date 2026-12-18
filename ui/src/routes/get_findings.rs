use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use counterparty::placing::port::Window;
use maud::{Markup, html};

use crate::newest_first::NewestFirst;
use crate::routes::inputs::{FindingsQueryIn, QueryIn};
use crate::ui::UiState;
use crate::views::finding_card::finding_card;
use crate::views::layout::{connection_status, page, read_status};
use crate::views::links::{ListLink, live_findings_link};
use crate::views::pager::{count_line, pager};
use crate::views::trouble::BrokerTrouble;

pub async fn get_findings(
    State(state): State<UiState>,
    QueryIn(query): QueryIn<FindingsQueryIn>,
) -> Result<Response, BrokerTrouble> {
    let filter = match query.filter() {
        Ok(filter) => filter,
        Err(error) => {
            let note = html! { p.problem { (error.to_string()) } };
            let body = findings_head(&query, note, true);
            let status = connection_status(state.broker().connection());
            return Ok((StatusCode::BAD_REQUEST, page("Findings", status, body)).into_response());
        }
    };
    let broker = state.broker();
    let followed_log = state.log().cursor().map(|cursor| cursor.log_id().clone());

    let counted = broker.findings(&filter, Window::new(0, 1)).await?;
    let newest_first = NewestFirst::new(query.upto, counted.total(), 20);
    let findings = match newest_first.window() {
        Some(window) => broker.findings(&filter, window).await?.into_items(),
        None => Vec::new(),
    };

    let live = followed_log
        .filter(|_| newest_first.is_newest())
        .map(|log_id| live_findings_link(&filter, counted.events_seq(), &log_id));
    let empty = match filter.is_empty() {
        true => "No findings yet.",
        false => "No findings match.",
    };
    let count = count_line(&newest_first, empty);
    let body = html! {
        (findings_head(&query, count, !filter.is_empty()))
        @if newest_first.is_newest() {
            p.missed hidden {
                "This page missed a stretch of the log. "
                a href=(ListLink::findings(&filter).page(None)) { "Reload" }
            }
        }
        section.cards
            data-live=[live]
            data-live-insert="afterbegin" {
            @for finding in findings.iter().rev() {
                (finding_card(finding))
            }
        }
        (pager(&newest_first, &ListLink::findings(&filter)))
    };

    let status = read_status(broker.connection(), counted.events_seq());
    Ok(page("Findings", status, body).into_response())
}

fn findings_head(query: &FindingsQueryIn, note: Markup, filtered: bool) -> Markup {
    html! {
        section.list-head {
            h1 { "Findings" }
            (note)
            form.filters method="get" action="/" {
                label { "Order" input name="order" value=[query.order.as_deref()]; }
                label { "Series" input name="series" value=[query.series.as_deref()]; }
                label { "Counterparty" input name="counterparty" value=[query.counterparty.as_deref()]; }
                label { "Ref" input name="ref" value=[query.reference.as_deref()]; }
                button type="submit" { "Filter" }
                @if filtered {
                    a href="/" { "Clear" }
                }
            }
        }
    }
}
