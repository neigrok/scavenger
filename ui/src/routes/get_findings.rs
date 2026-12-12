use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use maud::{Markup, html};
use serde::Deserialize;
use uuid::Uuid;

use crate::broker::findings::FindingFilter;
use crate::broker::ids::{ClientId, OrderId, ScheduleId};
use crate::broker::port::{BrokerError, Window};
use crate::newest_first::{NewerPage, NewestFirst};
use crate::routes::inputs::QueryIn;
use crate::ui::UiState;
use crate::views::finding_card::finding_card;
use crate::views::layout::{page, read_status};
use crate::views::links::findings_link;

#[derive(Deserialize)]
pub struct FindingsQueryIn {
    order: Option<String>,
    series: Option<String>,
    finder: Option<String>,
    #[serde(rename = "ref")]
    reference: Option<String>,
    upto: Option<u64>,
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

    pub fn head(&self, note: Markup, filtered: bool) -> Markup {
        html! {
            section.findings-head {
                h1 { "Findings" }
                (note)
                form.filters method="get" action="/" {
                    label { "Order" input name="order" value=[self.order.as_deref()]; }
                    label { "Series" input name="series" value=[self.series.as_deref()]; }
                    label { "Finder" input name="finder" value=[self.finder.as_deref()]; }
                    label { "Ref" input name="ref" value=[self.reference.as_deref()]; }
                    button type="submit" { "Filter" }
                    @if filtered {
                        a href="/" { "Clear" }
                    }
                }
            }
        }
    }
}

pub async fn get_findings(
    State(state): State<UiState>,
    QueryIn(query): QueryIn<FindingsQueryIn>,
) -> Result<Response, BrokerError> {
    let filter = match query.filter() {
        Ok(filter) => filter,
        Err(error) => {
            let note = html! { p.problem { (error.to_string()) } };
            let body = query.head(note, true);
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
        (query.head(count, !filter.is_empty()))
        section.cards {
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
