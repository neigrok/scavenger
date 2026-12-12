use maud::{Markup, html};

use crate::broker::orders::Order;
use crate::broker::schedules::{Schedule, SchedulePhase};
use crate::views::formats::{readable_time, short_id, state_badge};
use crate::views::links::{order_link, schedule_link, seeker_schedules_link};
use crate::views::orders::order_end;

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
                        td { a href=(schedule_link(schedule.id())) { (short_id(schedule.id().uuid())) } }
                        td { a href=(seeker_schedules_link(schedule.seeker())) { (schedule.seeker().as_str()) } }
                        td {
                            (state_badge(schedule.state().name()))
                            @if schedule.last_error().is_some() {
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

pub fn schedule_facts(schedule: &Schedule, current_order: Option<&Order>) -> Markup {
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
            dt { "Current order" }
            dd {
                @match current_order {
                    Some(order) => {
                        a href=(order_link(order.id())) { (short_id(order.id().uuid())) }
                        " " (state_badge(order.state().name())) " " (order_end(order))
                    }
                    None => { "none yet" }
                }
            }
            @if let Some(last_error) = schedule.last_error() {
                dt { "Last run failed" }
                dd.problem { (last_error) }
            }
        }
    }
}
