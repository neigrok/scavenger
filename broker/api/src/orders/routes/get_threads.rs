use axum::Json;
use axum::extract::State;
use broker_actions::orders::list_threads::ListThreads;

use crate::api_error::ApiError;
use crate::inputs::{Limits, QueryIn};
use crate::orders::schemas::{ThreadOut, ThreadsQueryIn};
use crate::router::ApiState;
use crate::wire::PageOut;

pub async fn get_threads(
    State(state): State<ApiState>,
    QueryIn(query): QueryIn<ThreadsQueryIn>,
) -> Result<Json<PageOut<ThreadOut>>, ApiError> {
    let page = Limits::lists().page(query.offset, query.limit)?;

    let threads = ListThreads::new(state.store()).run(query.state.map(Into::into), page).await?;

    Ok(Json(PageOut {
        items: threads
            .value()
            .items()
            .iter()
            .map(|thread| ThreadOut::new(thread, threads.at()))
            .collect(),
        offset: page.offset(),
        limit: page.limit(),
        total: threads.value().total(),
        events_seq: threads.events_seq().value(),
    }))
}
