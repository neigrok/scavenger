use axum::extract::{Query, State};
use maud::{Markup, html};
use serde::Deserialize;

use crate::broker::{BrokerError, ClientId, FindingFilter, OrderId, ScheduleId, Window};
use crate::newest_first::{NewerPage, NewestFirst};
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

impl FindingsQueryIn {
    pub fn filter(&self) -> FindingFilter {
        let typed = |value: &Option<String>| value.clone().filter(|value| !value.is_empty());

        FindingFilter::new(
            typed(&self.order).map(OrderId::new),
            typed(&self.series).map(ScheduleId::new),
            typed(&self.finder).map(ClientId::new),
            typed(&self.reference),
        )
    }
}

pub async fn get_findings(
    State(state): State<UiState>,
    Query(query): Query<FindingsQueryIn>,
) -> Result<Markup, BrokerError> {
    let filter = query.filter();
    let broker = state.broker();

    let counted = broker.findings(&filter, Window::new(0, 1)).await?;
    let newest_first = NewestFirst::new(query.upto, counted.total(), 20);
    let findings = match newest_first.window() {
        Some(window) => broker.findings(&filter, window).await?.into_items(),
        None => Vec::new(),
    };

    let body = html! {
        section.findings-head {
            h1 { "Findings" }
            p.count {
                @match (newest_first.shown(), filter.pairs().is_empty()) {
                    (Some(shown), _) if shown.start() == shown.end() => {
                        (shown.start()) " of " (counted.total())
                    }
                    (Some(shown), _) => {
                        (shown.start()) "–" (shown.end()) " of " (counted.total()) ", newest first"
                    }
                    (None, true) => "No findings yet.",
                    (None, false) => "No findings match.",
                }
            }
            form.filters method="get" action="/" {
                label { "Order" input name="order" value=[filter.order().map(OrderId::as_str)]; }
                label { "Series" input name="series" value=[filter.series().map(ScheduleId::as_str)]; }
                label { "Finder" input name="finder" value=[filter.finder().map(ClientId::as_str)]; }
                label { "Ref" input name="ref" value=[filter.reference()]; }
                button type="submit" { "Filter" }
                @if !filter.pairs().is_empty() {
                    a href="/" { "Clear" }
                }
            }
        }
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

    Ok(page(
        "Findings",
        read_status(broker.connection(), counted.events_seq()),
        body,
    ))
}
