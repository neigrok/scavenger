use axum::Json;
use axum::extract::{Path, State};
use broker_actions::slots::list_slots::ListSlots;

use crate::api_error::{ApiError, ErrorCode};
use crate::inputs::{Limits, QueryIn};
use crate::orders::schemas::parsed_order_id;
use crate::router::ApiState;
use crate::slots::schemas::{SlotOut, SlotsQueryIn};
use crate::wire::{ClientIdIn, PageOut};

pub async fn get_order_slots(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    QueryIn(query): QueryIn<SlotsQueryIn>,
) -> Result<Json<PageOut<SlotOut>>, ApiError> {
    let page = Limits::lists().page(query.offset, query.limit)?;
    let Some(order_id) = parsed_order_id(&id) else {
        return Err(ApiError::new(ErrorCode::NotFound, format!("no order {id}")));
    };

    let wanted_state = query.state.map(Into::into);
    let holder = query.holder.map(ClientIdIn::into_client_id);
    let Some(slots) =
        ListSlots::new(state.store()).run(order_id, wanted_state, holder, page).await?
    else {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!("no order {}", order_id.value()),
        ));
    };

    Ok(Json(PageOut {
        items: slots.value().items().iter().map(SlotOut::from).collect(),
        offset: page.offset(),
        limit: page.limit(),
        total: slots.value().total(),
        events_seq: slots.events_seq().value(),
    }))
}
