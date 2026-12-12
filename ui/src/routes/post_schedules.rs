use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use maud::html;

use crate::actions::create_schedule::{CreateSchedule, Creating};
use crate::forms::schedule_form::{ScheduleFormError, ScheduleFormIn};
use crate::routes::inputs::{FormIn, SameOrigin};
use crate::ui::UiState;
use crate::views::links::schedule_link;
use crate::views::schedules::schedule_form_page;
use crate::views::trouble::{failure_note, failure_status};

pub async fn post_schedules(
    State(state): State<UiState>,
    _: SameOrigin,
    FormIn(form): FormIn<ScheduleFormIn>,
) -> Response {
    let connection = state.broker().connection();
    let refused = |error: ScheduleFormError| {
        let note = html! { p.problem { (error.to_string()) } };
        let page = schedule_form_page(connection, &form, None, note);
        (StatusCode::UNPROCESSABLE_ENTITY, page).into_response()
    };
    let id = match form.schedule_id() {
        Ok(id) => id,
        Err(error) => return refused(error),
    };
    let terms = match form.terms() {
        Ok(terms) => terms,
        Err(error) => return refused(error),
    };

    let creating = CreateSchedule::new(state.broker(), state.new_ids()).run(id, &terms).await;

    match creating {
        Creating::Created(id) => Redirect::to(&schedule_link(id)).into_response(),
        Creating::IdTaken { owner, next_id } => {
            let note = html! {
                p.problem {
                    "Schedule " (id.uuid()) " is already made, by " (owner.as_str()) ", with other terms. "
                    "The form has a new id: send it again to make another."
                }
            };
            let form = form.with_id(next_id);
            let page = schedule_form_page(connection, &form, None, note);
            (StatusCode::CONFLICT, page).into_response()
        }
        Creating::Failed(error) => {
            let page = schedule_form_page(connection, &form, None, failure_note(&error));
            (failure_status(&error), page).into_response()
        }
    }
}
