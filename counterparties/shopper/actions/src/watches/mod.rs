pub mod place;
pub mod record;
pub mod settle;

use shopper_domain::search::OrderId;
use shopper_domain::task::TaskId;
use shopper_domain::watch::WatchId;

pub const ACTIVE_FOR: &str = "PT15M";

pub fn watch_id(task: TaskId, key: &str) -> WatchId {
    const NAMESPACE: uuid::Uuid = uuid::Uuid::from_u128(0x596c2a8b_4917_4e9b_9e8d_9a9d8a4b7f31);
    let name = format!("{task}:{key}");
    WatchId::new(uuid::Uuid::new_v5(&NAMESPACE, name.as_bytes()))
}

pub fn first_order_id(watch: WatchId) -> OrderId {
    const NAMESPACE: uuid::Uuid = uuid::Uuid::from_u128(0x1d7e6b50_5d1a_4a48_b9f6_0a2f8c3e7b11);
    OrderId::new(uuid::Uuid::new_v5(&NAMESPACE, watch.uuid().as_bytes()))
}
