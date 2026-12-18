use counterparty::placing::log::{EventKind, EventType, LoggedEvent};
use maud::{Markup, html};

use crate::live::live_stream::LiveView;
use crate::views::formats::{readable_time, short_id, state_badge};
use crate::views::links::{counterparty_link, order_link, owner_link, schedule_link};

// the events of the log page: all of them, or those of one type
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EventFilter {
    event_type: Option<EventType>,
}

pub struct LogRows {
    filter: EventFilter,
}

impl LogRows {
    pub fn new(filter: EventFilter) -> Self {
        Self { filter }
    }
}

impl EventFilter {
    pub fn new(event_type: Option<EventType>) -> Self {
        Self { event_type }
    }

    pub fn admits(&self, event: &LoggedEvent) -> bool {
        match (self.event_type, event.kind()) {
            (None, _) => true,
            (Some(event_type), Ok(kind)) => kind.event_type() == event_type,
            (Some(_), Err(_)) => false,
        }
    }

    pub fn event_type(&self) -> Option<EventType> {
        self.event_type
    }

    pub fn pairs(&self) -> Vec<(&'static str, String)> {
        let event_type = self.event_type.map(|event_type| ("type", event_type.name().to_string()));

        event_type.into_iter().collect()
    }
}

impl LiveView for LogRows {
    fn item(&self, event: &LoggedEvent) -> Option<Markup> {
        self.filter.admits(event).then(|| log_row(event))
    }
}

pub fn log_row(event: &LoggedEvent) -> Markup {
    html! {
        tr id=(format!("event-{}", event.seq().value())) {
            td.seq { (event.seq().value()) }
            td.nowrap { (readable_time(event.at())) }
            td { code { (event.type_name()) } }
            td {
                @match event.kind() {
                    Ok(EventKind::CounterpartyRegistered(counterparty)) => {
                        a href=(counterparty_link(counterparty.id())) { (counterparty.id().as_str()) }
                        " is registered as “" (counterparty.title()) "”"
                    }
                    Ok(EventKind::CounterpartyUnregistered(counterparty)) => {
                        a href=(counterparty_link(counterparty.id())) { (counterparty.id().as_str()) }
                        " unregistered"
                    }
                    Ok(EventKind::OrderPublished { order, owner, audience }) => {
                        a href=(owner_link(owner)) { (owner.as_str()) }
                        " published "
                        a href=(order_link(*order)) { (short_id(order.uuid())) }
                        ", offered to " (audience)
                        @match audience {
                            1 => " counterparty",
                            _ => " counterparties",
                        }
                    }
                    Ok(EventKind::OfferAnswered { order, counterparty, answer, reason }) => {
                        a href=(counterparty_link(counterparty)) { (counterparty.as_str()) }
                        " answered "
                        span.answer.(answer.name()) { (answer.name()) }
                        " to "
                        a href=(order_link(*order)) { (short_id(order.uuid())) }
                        @if let Some(reason) = reason {
                            ": " (reason)
                        }
                    }
                    Ok(EventKind::OfferLooked { order, counterparty, missed }) => {
                        a href=(counterparty_link(counterparty)) { (counterparty.as_str()) }
                        @match missed {
                            Some(_) => " keeps missing some of ",
                            None => " has looked for ",
                        }
                        a href=(order_link(*order)) { (short_id(order.uuid())) }
                        @if let Some(missed) = missed {
                            ": " (missed)
                        }
                    }
                    Ok(EventKind::OrderEnded { order, state }) => {
                        a href=(order_link(*order)) { (short_id(order.uuid())) }
                        " " (state_badge(state.name()))
                    }
                    Ok(EventKind::SlotsReserved { order, counterparty, numbers }) => {
                        @let numbers: Vec<String> = numbers.iter().map(u64::to_string).collect();
                        a href=(counterparty_link(counterparty)) { (counterparty.as_str()) }
                        " reserved slots " (numbers.join(", ")) " of "
                        a href=(order_link(*order)) { (short_id(order.uuid())) }
                    }
                    Ok(EventKind::FindingPosted(posted)) => {
                        @let finding = posted.finding(event.seq());
                        a href=(counterparty_link(finding.holder())) { (finding.holder().as_str()) }
                        " posted slot " (finding.n()) " of "
                        a href=(order_link(finding.order_id())) { (short_id(finding.order_id().uuid())) }
                        ": " (finding.envelope().title())
                    }
                    Ok(EventKind::SlotReleased { order, n, counterparty }) => {
                        a href=(counterparty_link(counterparty)) { (counterparty.as_str()) }
                        " released slot " (n) " of "
                        a href=(order_link(*order)) { (short_id(order.uuid())) }
                    }
                    Ok(EventKind::ScheduleChanged { schedule, state }) => {
                        "schedule "
                        a href=(schedule_link(*schedule)) { (schedule.uuid()) }
                        " " (state_badge(state.name()))
                    }
                    Err(unreadable) => {
                        span.problem { "can't be read: " (unreadable.reason()) }
                    }
                }
            }
        }
    }
}
