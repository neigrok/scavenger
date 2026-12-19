use axum::Json;
use axum::extract::State;
use broker_actions::orders::list_orders::ListOrders;
use broker_actions::repositories::{OrderFilter, Serves};
use broker_domain::order::OrderId;
use broker_domain::schedule::ScheduleId;

use crate::api_error::ApiError;
use crate::inputs::{Limits, QueryIn};
use crate::orders::schemas::{OrderOut, OrdersQueryIn};
use crate::router::ApiState;
use crate::wire::{ClientIdIn, PageOut};

pub async fn get_orders(
    State(state): State<ApiState>,
    QueryIn(query): QueryIn<OrdersQueryIn>,
) -> Result<Json<PageOut<OrderOut>>, ApiError> {
    let page = Limits::lists().page(query.offset, query.limit)?;
    let filter = OrderFilter {
        state: query.state.map(Into::into),
        owner: query.owner.map(ClientIdIn::into_client_id),
        series: query.series.map(|series| ScheduleId::new(series.into_uuid())),
        serves: query.serves.map_or(Serves::Anything, |served| {
            Serves::Order(OrderId::new(served.into_uuid()))
        }),
    };

    let orders = ListOrders::new(state.store()).run(&filter, page).await?;

    Ok(Json(PageOut {
        items: orders
            .value()
            .items()
            .iter()
            .map(|order| OrderOut::new(order, orders.at()))
            .collect(),
        offset: page.offset(),
        limit: page.limit(),
        total: orders.value().total(),
        events_seq: orders.events_seq().value(),
    }))
}
