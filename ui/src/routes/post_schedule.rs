use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use maud::html;

use crate::actions::change_schedule::{ChangeSchedule, Changing};
use crate::forms::schedule_form::ScheduleFormIn;
use crate::routes::inputs::{FormIn, SameOrigin, SchedulePath};
use crate::ui::UiState;
use crate::views::links::schedule_link;
use crate::views::schedules::{schedule_form_page, unmovable_page};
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

    let changing = ChangeSchedule::new(state.broker()).run(id, &terms).await;

    match changing {
        Changing::Changed(id) => Redirect::to(&schedule_link(id)).into_response(),
        Changing::Unmovable(unmovable) => unmovable_page(&unmovable, connection.client()),
        Changing::Failed(error) => {
            let page = schedule_form_page(connection, &form, Some(id), failure_note(&error));
            (failure_status(&error), page).into_response()
        }
    }
}
