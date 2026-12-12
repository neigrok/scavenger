use axum::extract::State;
use axum::response::{IntoResponse, Response};

use crate::broker::port::BrokerError;
use crate::broker::schedules::ScheduleMove;
use crate::routes::inputs::SchedulePath;
use crate::ui::UiState;
use crate::views::schedules::{end_page, unmovable};

pub async fn get_schedule_end(
    State(state): State<UiState>,
    SchedulePath(id): SchedulePath,
) -> Result<Response, BrokerError> {
    let broker = state.broker();
    let client = broker.connection().client();

    let read = broker.schedule(id).await?;

    let schedule = read.value();
    if !schedule.moves_by(client).contains(&ScheduleMove::End) {
        return Ok(unmovable(schedule, client));
    }
    Ok(end_page(broker.connection(), schedule).into_response())
}
