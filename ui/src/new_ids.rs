use uuid::Uuid;

use crate::broker::ids::OrderId;

pub trait NewIds: Send + Sync {
    fn order_id(&self) -> OrderId;
}

pub struct RandomIds;

impl NewIds for RandomIds {
    fn order_id(&self) -> OrderId {
        OrderId::new(Uuid::new_v4())
    }
}
