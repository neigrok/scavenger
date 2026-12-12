use axum::extract::State;
use axum::response::{IntoResponse, Response};
use maud::html;

use crate::broker::port::BrokerError;
use crate::broker::schedules::ScheduleMove;
use crate::forms::schedule_form::ScheduleFormIn;
use crate::routes::inputs::SchedulePath;
use crate::ui::UiState;
use crate::views::schedules::{schedule_form_page, unmovable};

pub async fn get_schedule_edit(
    State(state): State<UiState>,
    SchedulePath(id): SchedulePath,
) -> Result<Response, BrokerError> {
    let broker = state.broker();
    let client = broker.connection().client();

    let read = broker.schedule(id).await?;

    let schedule = read.value();
    if !schedule.moves_by(client).contains(&ScheduleMove::Change) {
        return Ok(unmovable(schedule, client));
    }
    let form = ScheduleFormIn::from(schedule);
    Ok(schedule_form_page(broker.connection(), &form, Some(id), html! {}).into_response())
}
