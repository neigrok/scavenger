use axum::Json;
use axum::extract::State;
use broker_actions::orders::list_orders::ListOrders;
use broker_actions::repositories::OrderFilter;
use broker_domain::client::ClientId;

use crate::api_error::ApiError;
use crate::inputs::{Limits, QueryIn};
use crate::orders::schemas::{OrderOut, OrdersQueryIn};
use crate::router::ApiState;
use crate::wire::PageOut;

pub async fn get_orders(
    State(state): State<ApiState>,
    QueryIn(query): QueryIn<OrdersQueryIn>,
) -> Result<Json<PageOut<OrderOut>>, ApiError> {
    let page = Limits::lists().page(query.offset, query.limit)?;
    let filter = OrderFilter {
        state: query.state.map(Into::into),
        seeker: query.seeker.map(ClientId::new),
    };

    let orders = ListOrders::new(state.store()).run(&filter, page).await?;

    Ok(Json(PageOut {
        items: orders.value().iter().map(|order| OrderOut::new(order, orders.at())).collect(),
        offset: page.offset(),
        limit: page.limit(),
        events_seq: orders.events_seq().value(),
    }))
}
