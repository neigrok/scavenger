use maud::{Markup, html};

use crate::broker::ids::OrderId;
use crate::broker::orders::{OrderEnd, OrderRead};
use crate::broker::port::BrokerError;
use crate::broker::schedules::{Schedule, SchedulePhase};
use crate::views::formats::{readable_time, short_id, state_badge};
use crate::views::links::{order_link, schedule_link, seeker_schedules_link};
use crate::views::trouble::failure_note;

pub struct LatestOrder {
    id: OrderId,
    read: Result<OrderRead, BrokerError>,
}

impl LatestOrder {
    pub fn new(id: OrderId, read: Result<OrderRead, BrokerError>) -> Self {
        Self { id, read }
    }
}

pub fn next_run(schedule: &Schedule) -> Markup {
    html! {
        @match schedule.phase() {
            SchedulePhase::Running { next_fire_at } => { (readable_time(next_fire_at)) }
            SchedulePhase::Paused => { "none while paused" }
            SchedulePhase::Ended => { "never" }
        }
    }
}

pub fn schedules_table(schedules: &[Schedule]) -> Markup {
    html! {
        table.schedules {
            thead {
                tr {
                    th { "Schedule" }
                    th { "Seeker" }
                    th { "State" }
                    th { "Cron" }
                    th { "Active for" }
                    th { "Template" }
                    th { "Next run" }
                }
            }
            tbody {
                @for schedule in schedules.iter().rev() {
                    tr {
                        td { a href=(schedule_link(schedule.id())) { (schedule.id().uuid()) } }
                        td { a href=(seeker_schedules_link(schedule.seeker())) { (schedule.seeker().as_str()) } }
                        td {
                            (state_badge(schedule.state().name()))
                            @if schedule.is_failing() {
                                " " span.state.failing { "failing" }
                            }
                        }
                        td { code { (schedule.terms().cron()) } }
                        td { code { (schedule.terms().active_for()) } }
                        td { code.glimpse { (schedule.terms().template().glimpse(60)) } }
                        td { (next_run(schedule)) }
                    }
                }
            }
        }
    }
}

pub fn schedule_facts(schedule: &Schedule, latest_order: Option<&LatestOrder>) -> Markup {
    html! {
        dl.facts {
            dt { "Id" }
            dd { code { (schedule.id().uuid()) } }
            dt { "Seeker" }
            dd { a href=(seeker_schedules_link(schedule.seeker())) { (schedule.seeker().as_str()) } }
            dt { "Cron" }
            dd { code { (schedule.terms().cron()) } " UTC" }
            dt { "Active for" }
            dd { code { (schedule.terms().active_for()) } }
            dt { "Next run" }
            dd { (next_run(schedule)) }
            dt { "Latest order" }
            dd {
                @match (latest_order, schedule.phase()) {
                    (Some(latest), _) => {
                        a href=(order_link(latest.id)) { (short_id(latest.id.uuid())) }
                        @match &latest.read {
                            Ok(read) => {
                                " " (state_badge(read.order().state().name())) " "
                                @match read.order().end() {
                                    None => { "until " (readable_time(read.order().active_until())) }
                                    Some(OrderEnd::Expired { at } | OrderEnd::Cancelled { at }) => {
                                        "at " (readable_time(at))
                                    }
                                }
                            }
                            Err(error) => { (failure_note(error)) }
                        }
                    }
                    (None, SchedulePhase::Running { .. } | SchedulePhase::Paused) => { "none yet" }
                    (None, SchedulePhase::Ended) => { "none" }
                }
            }
            @if let Some(last_error) = schedule.last_error() {
                dt { "Last run failed" }
                dd.problem { (last_error) }
            }
        }
    }
}
