use axum::extract::State;
use axum::response::{IntoResponse, Response};
use counterparty::placing::orders::OrderFilter;
use counterparty::placing::port::Window;
use counterparty::placing::schedules::SchedulePhase;
use maud::html;

use crate::newest_first::NewestFirst;
use crate::routes::inputs::{PageQueryIn, QueryIn, SchedulePath};
use crate::ui::UiState;
use crate::views::formats::state_badge;
use crate::views::layout::{page, read_status};
use crate::views::links::ListLink;
use crate::views::orders::orders_table;
use crate::views::pager::{count_line, pager};
use crate::views::schedules::{LatestOrder, schedule_facts, schedule_moves};
use crate::views::trouble::BrokerTrouble;

pub async fn get_schedule(
    State(state): State<UiState>,
    SchedulePath(schedule_id): SchedulePath,
    QueryIn(query): QueryIn<PageQueryIn>,
) -> Result<Response, BrokerTrouble> {
    let broker = state.broker();

    let read = broker.schedule(schedule_id).await?;
    let latest_order = match read.value().current_order() {
        Some(order) => Some(LatestOrder::new(order, broker.order(order).await)),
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
    let empty = match schedule.phase() {
        SchedulePhase::Running { .. } | SchedulePhase::Paused => "No orders yet.",
        SchedulePhase::Ended => "No orders.",
    };
    let title = format!("Schedule {}", schedule_id.uuid());
    let body = html! {
        section.item-head {
            h1 { (title) " " (state_badge(schedule.state().name())) }
            (schedule_facts(schedule, latest_order.as_ref()))
            (schedule_moves(schedule, broker.connection().client()))
        }
        section {
            h2 { "Template" }
            pre.content { (schedule.terms().template().text()) }
        }
        section {
            h2 { "Orders" }
            (count_line(&newest_first, empty))
            @if !orders.is_empty() {
                (orders_table(&orders))
            }
            (pager(&newest_first, &ListLink::schedule_orders(schedule_id)))
        }
    };

    let status = read_status(broker.connection(), read.events_seq());
    Ok(page(&title, status, body).into_response())
}
