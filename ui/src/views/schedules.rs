use axum::http::StatusCode;
use axum::response::Response;
use counterparty::placing::ids::{ClientId, OrderId, ScheduleId};
use counterparty::placing::orders::{OrderEnd, OrderRead};
use counterparty::placing::port::{BrokerError, Connection};
use counterparty::placing::schedules::{Schedule, ScheduleMove, SchedulePhase, Unmovable};
use maud::{Markup, html};

use crate::forms::answer_kind::AnswerKind;
use crate::forms::schedule_form::ScheduleFormIn;
use crate::views::formats::{readable_time, short_id, start_from, state_badge};
use crate::views::layout::{connection_status, page};
use crate::views::links::{
    edit_schedule_link, end_link, make_schedule_link, new_schedule_answering_link, order_link,
    owner_schedules_link, pause_link, resume_link, schedule_link,
};
use crate::views::trouble::{failure_note, trouble};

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
                    th { "Owner" }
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
                        td { a href=(owner_schedules_link(schedule.owner())) { (schedule.owner().as_str()) } }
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
            dt { "Owner" }
            dd { a href=(owner_schedules_link(schedule.owner())) { (schedule.owner().as_str()) } }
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

pub fn schedule_moves(schedule: &Schedule, client: &ClientId) -> Markup {
    let id = schedule.id();

    html! {
        @let moves = schedule.moves_by(client);
        @if !moves.is_empty() {
            div.moves {
                @for schedule_move in moves {
                    @match schedule_move {
                        ScheduleMove::Change => a.action href=(edit_schedule_link(id)) { "Change" },
                        ScheduleMove::Pause => form method="post" action=(pause_link(id)) {
                            button type="submit" { "Pause" }
                        },
                        ScheduleMove::Resume => form method="post" action=(resume_link(id)) {
                            button type="submit" { "Resume" }
                        },
                        ScheduleMove::End => a.action href=(end_link(id)) { "End…" },
                    }
                }
            }
        }
    }
}

pub fn schedule_form_page(
    connection: &Connection,
    form: &ScheduleFormIn,
    changed: Option<ScheduleId>,
    note: Markup,
) -> Markup {
    let heading = match changed {
        Some(schedule) => format!("Change schedule {}", schedule.uuid()),
        None => "Make a schedule".to_string(),
    };
    let action = match changed {
        Some(schedule) => schedule_link(schedule),
        None => make_schedule_link(),
    };
    let body = html! {
        section.list-head {
            h1 { (heading) }
            (note)
        }
        @if changed.is_none() {
            (start_from(&AnswerKind::all().map(|kind| (kind, new_schedule_answering_link(kind)))))
        }
        form.publish method="post" action=(action) {
            @if changed.is_none() {
                input type="hidden" name="id" value=(form.id);
            }
            label {
                "Template, the content of each order, a JSON object, sent as typed"
                textarea name="template" rows="10" spellcheck="false" { (form.template) }
            }
            label {
                "Cron, five fields in UTC: minute hour day-of-month month day-of-week"
                input name="cron" value=(form.cron) spellcheck="false";
            }
            label {
                "Active for, each order's duration, at least PT1M"
                input name="active_for" value=(form.active_for) spellcheck="false";
            }
            button type="submit" {
                @match changed {
                    Some(_) => "Save",
                    None => "Make",
                }
            }
        }
    };

    page(&heading, connection_status(connection), body)
}

pub fn end_page(connection: &Connection, schedule: &Schedule) -> Markup {
    let title = format!("End schedule {}", schedule.id().uuid());
    let body = html! {
        section.trouble {
            h1 { (title) "?" }
            p { "An ended schedule never runs again, and can't be changed, paused or resumed. Its latest order runs out on its own." }
            form.cancel method="post" action=(end_link(schedule.id())) {
                button type="submit" { "End this schedule" }
            }
            p { a href=(schedule_link(schedule.id())) { "Keep it" } }
        }
    };

    page(&title, connection_status(connection), body)
}

pub fn unmovable_page(unmovable: &Unmovable, client: &ClientId) -> Response {
    match unmovable {
        Unmovable::NotOwner(owner) => {
            let detail = format!(
                "it is {}'s, and the UI acts as {}",
                owner.as_str(),
                client.as_str()
            );
            trouble(
                StatusCode::FORBIDDEN,
                "This schedule isn't the UI's",
                &detail,
            )
        }
        Unmovable::Ended => {
            let detail =
                "an ended schedule never runs again, and can't be changed, paused or resumed";
            trouble(StatusCode::CONFLICT, "This schedule has ended", detail)
        }
    }
}
