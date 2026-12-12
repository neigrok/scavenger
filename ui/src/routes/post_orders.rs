use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use maud::html;

use crate::actions::publish_order::{PublishOrder, Publishing};
use crate::forms::publish_order_form::PublishFormIn;
use crate::routes::inputs::{FormIn, SameOrigin};
use crate::ui::UiState;
use crate::views::links::order_link;
use crate::views::orders::publish_page;
use crate::views::trouble::{failure_note, failure_status};

pub async fn post_orders(
    State(state): State<UiState>,
    _: SameOrigin,
    FormIn(form): FormIn<PublishFormIn>,
) -> Response {
    let connection = state.broker().connection();
    let order = match form.new_order(state.clock().now()) {
        Ok(order) => order,
        Err(error) => {
            let note = html! { p.problem { (error.to_string()) } };
            let page = publish_page(connection, &form, note);
            return (StatusCode::UNPROCESSABLE_ENTITY, page).into_response();
        }
    };

    let publishing = PublishOrder::new(state.broker(), state.new_ids()).run(&order).await;

    match publishing {
        Publishing::Published(id) => Redirect::to(&order_link(id)).into_response(),
        Publishing::IdTaken { conflict, next_id } => {
            let form = form.with_id(next_id);
            let page = publish_page(connection, &form, failure_note(&conflict));
            (failure_status(&conflict), page).into_response()
        }
        Publishing::Failed(error) => {
            let page = publish_page(connection, &form, failure_note(&error));
            (failure_status(&error), page).into_response()
        }
    }
}
