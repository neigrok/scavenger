use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use counterparty::placing::port::Window;
use counterparty::placing::schedules::ScheduleState;
use maud::{Markup, html};

use crate::newest_first::NewestFirst;
use crate::routes::inputs::{QueryIn, SchedulesQueryIn};
use crate::ui::UiState;
use crate::views::layout::{connection_status, page, read_status};
use crate::views::links::{ListLink, new_schedule_link};
use crate::views::pager::{count_line, pager};
use crate::views::schedules::schedules_table;
use crate::views::trouble::BrokerTrouble;

pub async fn get_schedules(
    State(state): State<UiState>,
    QueryIn(query): QueryIn<SchedulesQueryIn>,
) -> Result<Response, BrokerTrouble> {
    let filter = match query.filter() {
        Ok(filter) => filter,
        Err(error) => {
            let note = html! { p.problem { (error.to_string()) } };
            let body = schedules_head(&query, note, true);
            let status = connection_status(state.broker().connection());
            return Ok((StatusCode::BAD_REQUEST, page("Schedules", status, body)).into_response());
        }
    };
    let broker = state.broker();

    let counted = broker.schedules(&filter, Window::new(0, 1)).await?;
    let newest_first = NewestFirst::new(query.upto, counted.total(), 50);
    let schedules = match newest_first.window() {
        Some(window) => broker.schedules(&filter, window).await?.into_items(),
        None => Vec::new(),
    };

    let empty = match filter.is_empty() {
        true => "No schedules yet.",
        false => "No schedules match.",
    };
    let body = html! {
        (schedules_head(&query, count_line(&newest_first, empty), !filter.is_empty()))
        @if !schedules.is_empty() {
            (schedules_table(&schedules))
        }
        (pager(&newest_first, &ListLink::schedules(&filter)))
    };

    let status = read_status(broker.connection(), counted.events_seq());
    Ok(page("Schedules", status, body).into_response())
}

fn schedules_head(query: &SchedulesQueryIn, note: Markup, filtered: bool) -> Markup {
    html! {
        section.list-head {
            h1 {
                "Schedules"
                a.action href=(new_schedule_link()) { "Make a schedule" }
            }
            (note)
            form.filters method="get" action="/schedules" {
                label {
                    "State"
                    select name="state" {
                        option value="" { "any" }
                        @for state in ScheduleState::all() {
                            option value=(state.name()) selected[query.state.as_deref() == Some(state.name())] {
                                (state.name())
                            }
                        }
                    }
                }
                label { "Owner" input name="owner" value=[query.owner.as_deref()]; }
                button type="submit" { "Filter" }
                @if filtered {
                    a href="/schedules" { "Clear" }
                }
            }
        }
    }
}
