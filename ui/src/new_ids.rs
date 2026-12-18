use uuid::Uuid;

use counterparty::placing::ids::{OrderId, ScheduleId};

pub trait NewIds: Send + Sync {
    fn order_id(&self) -> OrderId;

    fn schedule_id(&self) -> ScheduleId;
}

pub struct RandomIds;

impl NewIds for RandomIds {
    fn order_id(&self) -> OrderId {
        OrderId::new(Uuid::new_v4())
    }

    fn schedule_id(&self) -> ScheduleId {
        ScheduleId::new(Uuid::new_v4())
    }
}
