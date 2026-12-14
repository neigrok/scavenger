use axum::extract::State;
use axum::response::{IntoResponse, Response};

use crate::routes::inputs::SchedulePath;
use crate::ui::UiState;
use crate::views::schedules::{end_page, unmovable_page};
use crate::views::trouble::BrokerTrouble;

pub async fn get_schedule_end(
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

    Ok(end_page(broker.connection(), schedule).into_response())
}
