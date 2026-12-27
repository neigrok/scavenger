pub mod due;
pub mod end_watches;
pub mod list_tasks;
pub mod plan;
pub mod read_task;
pub mod report;
pub mod show_offers;
pub mod start_task;
pub mod stop_task;
pub mod take_turn;
pub mod task_agent;
pub mod tell_market;
pub mod tell_task;
pub mod wake_watches;
pub mod watch_task;

use crate::repositories::{
    ChoiceRepository, ListingRepository, ShelfRepository, TaskReportRepository, TaskRepository,
    TaskSearchRepository, WatchScheduleRepository,
};

#[derive(Clone, Copy)]
pub struct TaskTables<'a> {
    pub tasks: &'a dyn TaskRepository,
    pub searches: &'a dyn TaskSearchRepository,
    pub listings: &'a dyn ListingRepository,
    pub reports: &'a dyn TaskReportRepository,
    pub schedules: &'a dyn WatchScheduleRepository,
    pub choices: &'a dyn ChoiceRepository,
    pub shelves: &'a dyn ShelfRepository,
}

impl<'a> TaskTables<'a> {
    pub fn new(
        tasks: &'a dyn TaskRepository,
        searches: &'a dyn TaskSearchRepository,
        listings: &'a dyn ListingRepository,
        reports: &'a dyn TaskReportRepository,
        schedules: &'a dyn WatchScheduleRepository,
        choices: &'a dyn ChoiceRepository,
        shelves: &'a dyn ShelfRepository,
    ) -> Self {
        Self {
            tasks,
            searches,
            listings,
            reports,
            schedules,
            choices,
            shelves,
        }
    }
}

pub fn task_id(
    chat: shopper_domain::session::SessionId,
    call_id: &str,
) -> shopper_domain::task::TaskId {
    const NAMESPACE: uuid::Uuid = uuid::Uuid::from_u128(0x3c1e0b5e_6a57_4f6d_92f4_a38f7f1d6a01);
    let name = format!("{chat}:{call_id}");
    shopper_domain::task::TaskId::new(uuid::Uuid::new_v5(&NAMESPACE, name.as_bytes()))
}

pub fn order_id(
    task: shopper_domain::task::TaskId,
    call_id: &str,
) -> shopper_domain::search::OrderId {
    const NAMESPACE: uuid::Uuid = uuid::Uuid::from_u128(0x8e2a6c13_9b4d_4c21_b7a8_6f3d9e5c1b02);
    let name = format!("{task}:{call_id}");
    shopper_domain::search::OrderId::new(uuid::Uuid::new_v5(&NAMESPACE, name.as_bytes()))
}
