use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use maud::html;

use crate::forms::schedule_form::ScheduleFormIn;
use crate::routes::inputs::{FormIn, SameOrigin, SchedulePath};
use crate::ui::UiState;
use crate::views::links::schedule_link;
use crate::views::schedules::schedule_form_page;
use crate::views::trouble::{failure_note, failure_status};

pub async fn post_schedule(
    State(state): State<UiState>,
    _: SameOrigin,
    SchedulePath(id): SchedulePath,
    FormIn(form): FormIn<ScheduleFormIn>,
) -> Response {
    let connection = state.broker().connection();
    let terms = match form.terms() {
        Ok(terms) => terms,
        Err(error) => {
            let note = html! { p.problem { (error.to_string()) } };
            let page = schedule_form_page(connection, &form, Some(id), note);
            return (StatusCode::UNPROCESSABLE_ENTITY, page).into_response();
        }
    };

    match state.broker().save_schedule(id, &terms).await {
        Ok(saved) => Redirect::to(&schedule_link(saved.value().id())).into_response(),
        Err(error) => {
            let page = schedule_form_page(connection, &form, Some(id), failure_note(&error));
            (failure_status(&error), page).into_response()
        }
    }
}
