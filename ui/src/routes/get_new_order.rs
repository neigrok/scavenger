use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use maud::html;

use crate::forms::answer_kind::AnswerKind;
use crate::forms::publish_order_form::PublishFormIn;
use crate::routes::inputs::{NewFormQueryIn, QueryIn};
use crate::ui::UiState;
use crate::views::orders::publish_page;

pub async fn get_new_order(
    State(state): State<UiState>,
    QueryIn(query): QueryIn<NewFormQueryIn>,
) -> Response {
    let connection = state.broker().connection();
    let id = state.new_ids().order_id();

    let kind = match query.kind() {
        Ok(kind) => kind,
        Err(error) => {
            let note = html! { p.problem { (error.to_string()) } };
            let form = PublishFormIn::new(id, AnswerKind::Items);
            return (
                StatusCode::BAD_REQUEST,
                publish_page(connection, &form, note),
            )
                .into_response();
        }
    };

    let form = PublishFormIn::new(id, kind);

    publish_page(connection, &form, html! {}).into_response()
}
