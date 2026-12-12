use axum::Json;
use axum::extract::State;
use broker_actions::slots::list_findings::ListFindings;

use crate::api_error::ApiError;
use crate::findings::schemas::FindingsQueryIn;
use crate::inputs::{Limits, QueryIn};
use crate::router::ApiState;
use crate::slots::schemas::SlotOut;
use crate::wire::PageOut;

pub async fn get_findings(
    State(state): State<ApiState>,
    QueryIn(query): QueryIn<FindingsQueryIn>,
) -> Result<Json<PageOut<SlotOut>>, ApiError> {
    let page = Limits::lists().page(query.offset, query.limit)?;
    let filter = query.filter();

    let findings = ListFindings::new(state.store()).run(&filter, page).await?;

    Ok(Json(PageOut {
        items: findings.value().items().iter().map(SlotOut::from).collect(),
        offset: page.offset(),
        limit: page.limit(),
        total: findings.value().total(),
        events_seq: findings.events_seq().value(),
    }))
}
