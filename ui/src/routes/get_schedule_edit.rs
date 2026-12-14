use axum::extract::State;
use axum::response::{IntoResponse, Response};
use maud::html;

use crate::forms::schedule_form::ScheduleFormIn;
use crate::routes::inputs::SchedulePath;
use crate::ui::UiState;
use crate::views::schedules::{schedule_form_page, unmovable_page};
use crate::views::trouble::BrokerTrouble;

pub async fn get_schedule_edit(
    State(state): State<UiState>,
    SchedulePath(id): SchedulePath,
) -> Result<Response, BrokerTrouble> {
    let broker = state.broker();
    let client = broker.connection().client();

    let read = broker.schedule(id).await?;

    let schedule = read.value();
    if let Err(unmovable) = schedule.movable_by(client) {
        return Ok(unmovable_page(&unmovable, client));
    }

    let form = ScheduleFormIn::from(schedule);
    Ok(schedule_form_page(broker.connection(), &form, Some(id), html! {}).into_response())
}
