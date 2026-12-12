use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use maud::html;
use uuid::Uuid;

use crate::broker::ids::OrderId;
use crate::broker::orders::OrderState;
use crate::broker::port::{BrokerError, Window};
use crate::broker::slots::Slot;
use crate::newest_first::NewestFirst;
use crate::routes::inputs::{PageQueryIn, PathIn, QueryIn};
use crate::ui::UiState;
use crate::views::finding_card::finding_card;
use crate::views::formats::{short_id, state_badge};
use crate::views::layout::{page, read_status};
use crate::views::links::ListLink;
use crate::views::orders::{cancel_button, offers_table, order_facts, slots_table};
use crate::views::pager::{count_line, pager};
use crate::views::trouble::trouble;

pub async fn get_order(
    State(state): State<UiState>,
    PathIn(id): PathIn<String>,
    QueryIn(query): QueryIn<PageQueryIn>,
) -> Result<Response, BrokerError> {
    let Ok(id) = Uuid::parse_str(&id) else {
        let detail = format!("{id:?} isn't an order id");
        return Ok(trouble(StatusCode::NOT_FOUND, "No such order", &detail));
    };
    let order_id = OrderId::new(id);
    let broker = state.broker();

    let read = broker.order(order_id).await?;
    let counted = broker.slots(order_id, Window::new(0, 1)).await?;
    let newest_first = NewestFirst::new(query.upto, counted.total(), 20);
    let slots = match newest_first.window() {
        Some(window) => broker.slots(order_id, window).await?.into_items(),
        None => Vec::new(),
    };

    let order = read.order();
    let findings: Vec<_> = slots.iter().rev().filter_map(Slot::finding).collect();
    let title = format!("Order {}", short_id(order_id.uuid()));
    let body = html! {
        section.item-head {
            h1 { (title) " " (state_badge(order.state().name())) }
            (order_facts(order))
            @if order.state() == OrderState::Active && order.seeker() == broker.connection().client() {
                (cancel_button(order))
            }
        }
        section {
            h2 { "Content" }
            pre.content { (order.content().text()) }
        }
        section {
            h2 { "Offers" }
            (offers_table(read.offers(), read.summary()))
        }
        section {
            h2 { "Slots" }
            (count_line(&newest_first, "No slots yet."))
            @if !findings.is_empty() {
                section.cards {
                    @for finding in &findings {
                        (finding_card(finding))
                    }
                }
            }
            @if !slots.is_empty() {
                (slots_table(&slots))
            }
            (pager(&newest_first, &ListLink::order_slots(order_id)))
        }
    };

    let status = read_status(broker.connection(), read.events_seq());
    Ok(page(&title, status, body).into_response())
}
