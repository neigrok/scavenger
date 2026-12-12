use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use maud::html;
use uuid::Uuid;

use crate::broker::ids::ScheduleId;
use crate::broker::orders::{OrderFilter, OrderRead};
use crate::broker::port::{BrokerError, Window};
use crate::newest_first::NewestFirst;
use crate::routes::inputs::{PageQueryIn, PathIn, QueryIn};
use crate::ui::UiState;
use crate::views::formats::{short_id, state_badge};
use crate::views::layout::{page, read_status};
use crate::views::links::ListLink;
use crate::views::orders::orders_table;
use crate::views::pager::{count_line, pager};
use crate::views::schedules::schedule_facts;
use crate::views::trouble::trouble;

pub async fn get_schedule(
    State(state): State<UiState>,
    PathIn(id): PathIn<String>,
    QueryIn(query): QueryIn<PageQueryIn>,
) -> Result<Response, BrokerError> {
    let Ok(id) = Uuid::parse_str(&id) else {
        let detail = format!("{id:?} isn't a schedule id");
        return Ok(trouble(StatusCode::NOT_FOUND, "No such schedule", &detail));
    };
    let schedule_id = ScheduleId::new(id);
    let broker = state.broker();

    let read = broker.schedule(schedule_id).await?;
    let current_order = match read.value().current_order() {
        Some(order) => Some(broker.order(order).await?),
        None => None,
    };

    let series = OrderFilter::by_series(schedule_id);
    let counted = broker.orders(&series, Window::new(0, 1)).await?;
    let newest_first = NewestFirst::new(query.upto, counted.total(), 50);
    let orders = match newest_first.window() {
        Some(window) => broker.orders(&series, window).await?.into_items(),
        None => Vec::new(),
    };

    let schedule = read.value();
    let title = format!("Schedule {}", short_id(id));
    let body = html! {
        section.item-head {
            h1 { (title) " " (state_badge(schedule.state().name())) }
            (schedule_facts(schedule, current_order.as_ref().map(OrderRead::order)))
        }
        section {
            h2 { "Template" }
            pre.content { (schedule.terms().template().text()) }
        }
        section {
            h2 { "Orders" }
            (count_line(&newest_first, "No orders yet."))
            @if !orders.is_empty() {
                (orders_table(&orders))
            }
            (pager(&newest_first, &ListLink::schedule_orders(schedule_id)))
        }
    };

    let status = read_status(broker.connection(), read.events_seq());
    Ok(page(&title, status, body).into_response())
}
