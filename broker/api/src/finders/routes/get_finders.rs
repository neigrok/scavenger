use axum::Json;
use axum::extract::State;
use broker_actions::finders::list_finders::ListFinders;

use crate::api_error::ApiError;
use crate::finders::schemas::{FinderOut, FindersQueryIn};
use crate::inputs::{Limits, QueryIn};
use crate::router::ApiState;
use crate::wire::PageOut;

pub async fn get_finders(
    State(state): State<ApiState>,
    QueryIn(query): QueryIn<FindersQueryIn>,
) -> Result<Json<PageOut<FinderOut>>, ApiError> {
    let page = Limits::lists().page(query.offset, query.limit)?;
    let state_filter = query.state.map(Into::into);

    let finders = ListFinders::new(state.store()).run(state_filter, page).await?;

    Ok(Json(PageOut {
        items: finders.value().items().iter().map(FinderOut::from).collect(),
        offset: page.offset(),
        limit: page.limit(),
        total: finders.value().total(),
        events_seq: finders.events_seq().value(),
    }))
}
