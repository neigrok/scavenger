use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use maud::html;

use crate::broker::port::BrokerError;
use crate::publish_form::PublishFormIn;
use crate::routes::inputs::{FormIn, SameOrigin};
use crate::ui::UiState;
use crate::views::links::order_link;
use crate::views::orders::publish_page;

pub async fn post_orders(
    State(state): State<UiState>,
    _: SameOrigin,
    FormIn(form): FormIn<PublishFormIn>,
) -> Response {
    let order = match form.new_order(state.clock().now()) {
        Ok(order) => order,
        Err(error) => {
            let note = html! { p.problem { (error.to_string()) } };
            return (StatusCode::UNPROCESSABLE_ENTITY, publish_page(&form, note)).into_response();
        }
    };
    let broker = state.broker();

    let refusal = match broker.publish(&order).await {
        Ok(published) => return Redirect::to(&order_link(published.order().id())).into_response(),
        Err(error) => error,
    };
    let BrokerError::Refused {
        status,
        code,
        message,
    } = refusal
    else {
        let note = html! { p.problem { (refusal.to_string()) } };
        return (StatusCode::BAD_GATEWAY, publish_page(&form, note)).into_response();
    };
    let note = html! { p.problem { code { (code) } " " (message) } };
    if code != "id_conflict" {
        return (status, publish_page(&form, note)).into_response();
    }

    match broker.order(order.id()).await {
        Ok(existing)
            if existing.order().is_published_from(&order, broker.connection().client()) =>
        {
            Redirect::to(&order_link(order.id())).into_response()
        }
        Ok(_) | Err(_) => {
            let form = form.with_id(state.order_ids().new_order_id());
            (status, publish_page(&form, note)).into_response()
        }
    }
}
