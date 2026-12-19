use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use maud::html;

use crate::forms::answer_kind::AnswerKind;
use crate::forms::schedule_form::ScheduleFormIn;
use crate::routes::inputs::{NewFormQueryIn, QueryIn};
use crate::ui::UiState;
use crate::views::schedules::schedule_form_page;

pub async fn get_new_schedule(
    State(state): State<UiState>,
    QueryIn(query): QueryIn<NewFormQueryIn>,
) -> Response {
    let connection = state.broker().connection();
    let id = state.new_ids().schedule_id();

    let kind = match query.kind() {
        Ok(kind) => kind,
        Err(error) => {
            let note = html! { p.problem { (error.to_string()) } };
            let form = ScheduleFormIn::new(id, AnswerKind::Items);
            let page = schedule_form_page(connection, &form, None, note);
            return (StatusCode::BAD_REQUEST, page).into_response();
        }
    };

    let form = ScheduleFormIn::new(id, kind);

    schedule_form_page(connection, &form, None, html! {}).into_response()
}
