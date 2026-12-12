use axum::extract::State;
use maud::{Markup, html};

use crate::forms::schedule_form::ScheduleFormIn;
use crate::ui::UiState;
use crate::views::schedules::schedule_form_page;

pub async fn get_new_schedule(State(state): State<UiState>) -> Markup {
    let form = ScheduleFormIn::new(state.new_ids().schedule_id());

    schedule_form_page(state.broker().connection(), &form, None, html! {})
}
