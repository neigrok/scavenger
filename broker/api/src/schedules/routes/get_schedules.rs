use axum::Json;
use axum::extract::State;
use broker_actions::repositories::ScheduleFilter;
use broker_actions::schedules::list_schedules::ListSchedules;

use crate::api_error::ApiError;
use crate::inputs::{Limits, QueryIn};
use crate::router::ApiState;
use crate::schedules::schemas::{ScheduleOut, SchedulesQueryIn};
use crate::wire::{ClientIdIn, PageOut};

pub async fn get_schedules(
    State(state): State<ApiState>,
    QueryIn(query): QueryIn<SchedulesQueryIn>,
) -> Result<Json<PageOut<ScheduleOut>>, ApiError> {
    let page = Limits::lists().page(query.offset, query.limit)?;
    let filter = ScheduleFilter {
        state: query.state.map(Into::into),
        seeker: query.seeker.map(ClientIdIn::into_client_id),
    };

    let schedules = ListSchedules::new(state.store()).run(&filter, page).await?;

    Ok(Json(PageOut {
        items: schedules.value().items().iter().map(ScheduleOut::from).collect(),
        offset: page.offset(),
        limit: page.limit(),
        total: schedules.value().total(),
        events_seq: schedules.events_seq().value(),
    }))
}
