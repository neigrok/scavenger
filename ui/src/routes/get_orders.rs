use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use counterparty::placing::orders::OrderState;
use counterparty::placing::port::Window;
use maud::{Markup, html};

use crate::newest_first::NewestFirst;
use crate::routes::inputs::{OrdersQueryIn, QueryIn};
use crate::ui::UiState;
use crate::views::layout::{connection_status, page, read_status};
use crate::views::links::{ListLink, new_order_link};
use crate::views::orders::{orders_table, threads_list};
use crate::views::pager::{count_line, pager};
use crate::views::trouble::BrokerTrouble;

pub async fn get_orders(
    State(state): State<UiState>,
    QueryIn(query): QueryIn<OrdersQueryIn>,
) -> Result<Response, BrokerTrouble> {
    let filter = match query.filter() {
        Ok(filter) => filter,
        Err(error) => {
            let note = html! { p.problem { (error.to_string()) } };
            let body = orders_head(&query, note, true);
            let status = connection_status(state.broker().connection());
            return Ok((StatusCode::BAD_REQUEST, page("Orders", status, body)).into_response());
        }
    };
    let broker = state.broker();

    // unfiltered, the orders are read as threads; a filter answers the orders it matches, each naming the one it serves
    if filter.is_empty() {
        let counted = broker.threads(None, Window::new(0, 1)).await?;
        let newest_first = NewestFirst::new(query.upto, counted.total(), 50);
        let threads = match newest_first.window() {
            Some(window) => broker.threads(None, window).await?.into_items(),
            None => Vec::new(),
        };

        let body = html! {
            (orders_head(&query, count_line(&newest_first, "No orders yet."), false))
            @if !threads.is_empty() {
                (threads_list(&threads))
            }
            (pager(&newest_first, &ListLink::orders(&filter)))
        };

        let status = read_status(broker.connection(), counted.events_seq());
        return Ok(page("Orders", status, body).into_response());
    }

    let counted = broker.orders(&filter, Window::new(0, 1)).await?;
    let newest_first = NewestFirst::new(query.upto, counted.total(), 50);
    let orders = match newest_first.window() {
        Some(window) => broker.orders(&filter, window).await?.into_items(),
        None => Vec::new(),
    };

    let body = html! {
        (orders_head(&query, count_line(&newest_first, "No orders match."), true))
        @if !orders.is_empty() {
            (orders_table(&orders))
        }
        (pager(&newest_first, &ListLink::orders(&filter)))
    };

    let status = read_status(broker.connection(), counted.events_seq());
    Ok(page("Orders", status, body).into_response())
}

fn orders_head(query: &OrdersQueryIn, note: Markup, filtered: bool) -> Markup {
    html! {
        section.list-head {
            h1 {
                "Orders"
                a.action href=(new_order_link()) { "Publish an order" }
            }
            (note)
            form.filters method="get" action="/orders" {
                label {
                    "State"
                    select name="state" {
                        option value="" { "any" }
                        @for state in OrderState::all() {
                            option value=(state.name()) selected[query.state.as_deref() == Some(state.name())] {
                                (state.name())
                            }
                        }
                    }
                }
                label { "Owner" input name="owner" value=[query.owner.as_deref()]; }
                label { "Series" input name="series" value=[query.series.as_deref()]; }
                button type="submit" { "Filter" }
                @if filtered {
                    a href="/orders" { "Clear" }
                }
            }
        }
    }
}
