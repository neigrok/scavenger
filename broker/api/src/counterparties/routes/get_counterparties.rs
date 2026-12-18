use axum::Json;
use axum::extract::State;
use broker_actions::counterparties::list_counterparties::ListCounterparties;

use crate::api_error::ApiError;
use crate::counterparties::schemas::{CounterpartiesQueryIn, CounterpartyOut};
use crate::inputs::{Limits, QueryIn};
use crate::router::ApiState;
use crate::wire::PageOut;

pub async fn get_counterparties(
    State(state): State<ApiState>,
    QueryIn(query): QueryIn<CounterpartiesQueryIn>,
) -> Result<Json<PageOut<CounterpartyOut>>, ApiError> {
    let page = Limits::lists().page(query.offset, query.limit)?;
    let state_filter = query.state.map(Into::into);

    let counterparties = ListCounterparties::new(state.store()).run(state_filter, page).await?;

    Ok(Json(PageOut {
        items: counterparties.value().items().iter().map(CounterpartyOut::from).collect(),
        offset: page.offset(),
        limit: page.limit(),
        total: counterparties.value().total(),
        events_seq: counterparties.events_seq().value(),
    }))
}
