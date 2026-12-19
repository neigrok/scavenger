use counterparty::placing::ids::OrderId;
use counterparty::placing::orders::{Offer, Order, OrderEnd, Summary, Thread};
use counterparty::placing::port::Connection;
use counterparty::placing::slots::Slot;
use maud::{Markup, html};

use crate::forms::answer_kind::AnswerKind;
use crate::forms::publish_order_form::PublishFormIn;
use crate::forms::quick_duration::QuickDuration;
use crate::views::formats::{readable_time, short_id, start_from, state_badge};
use crate::views::layout::{connection_status, page};
use crate::views::links::{
    cancel_link, counterparty_link, new_order_answering_link, order_link, owner_link, publish_link,
    schedule_link,
};

pub fn order_end(order: &Order) -> Markup {
    html! {
        @match order.end() {
            None => { "until " (readable_time(order.active_until())) }
            Some(OrderEnd::Expired { at }) => { "expired " (readable_time(at)) }
            Some(OrderEnd::Cancelled { at }) => { "cancelled " (readable_time(at)) }
        }
    }
}

pub fn orders_table(orders: &[Order]) -> Markup {
    html! {
        table.orders {
            thead {
                tr {
                    th { "Published" }
                    th { "Order" }
                    th { "Owner" }
                    th { "State" }
                    th { "Content" }
                    th { "Ends" }
                }
            }
            tbody {
                @for order in orders.iter().rev() {
                    tr {
                        td { (readable_time(order.published_at())) }
                        td {
                            a href=(order_link(order.id())) { (short_id(order.id().uuid())) }
                            @if let Some(served) = order.serves() {
                                span.serves { "serves " a href=(order_link(served)) { (short_id(served.uuid())) } }
                            }
                        }
                        td { a href=(owner_link(order.owner())) { (order.owner().as_str()) } }
                        td { (state_badge(order.state().name())) }
                        td { code.glimpse { (order.content().glimpse(80)) } }
                        td { (order_end(order)) }
                    }
                }
            }
        }
    }
}

// threads, the newest started first, each order under the one it serves
pub fn threads_list(threads: &[Thread]) -> Markup {
    html! {
        section.threads {
            @for thread in threads.iter().rev() {
                (thread_tree(thread, None))
            }
        }
    }
}

// an order with, under it, the orders serving it; each folds away with what is below it, and the one this page is
// about stands out
pub fn thread_tree(thread: &Thread, here: Option<OrderId>) -> Markup {
    let order = thread.order();
    let summary = thread.summary();
    let is_here = here == Some(order.id());

    html! {
        details.thread.here[is_here] open {
            summary {
                a href=(order_link(order.id())) { (short_id(order.id().uuid())) }
                a href=(owner_link(order.owner())) { (order.owner().as_str()) }
                (state_badge(order.state().name()))
                span.when { (readable_time(order.published_at())) ", " (order_end(order)) }
                span.counts {
                    (summary.yes()) " yes · " (summary.no()) " no · " (summary.unanswered()) " unanswered · "
                    (summary.findings()) " findings"
                }
                @if thread.below() > 0 {
                    span.folded { (thread.below()) " below" }
                }
            }
            code.glimpse { (order.content().glimpse(160)) }
            @if !thread.serving().is_empty() {
                div.serving {
                    @for serving in thread.serving() {
                        (thread_tree(serving, here))
                    }
                }
            }
        }
    }
}

pub fn order_facts(order: &Order) -> Markup {
    html! {
        dl.facts {
            dt { "Id" }
            dd { code { (order.id().uuid()) } }
            dt { "Owner" }
            dd { a href=(owner_link(order.owner())) { (order.owner().as_str()) } }
            @if let Some(series) = order.series() {
                dt { "Series" }
                dd { a href=(schedule_link(series)) { (series.uuid()) } }
            }
            @if let Some(served) = order.serves() {
                dt { "Serves" }
                dd { a href=(order_link(served)) { (served.uuid()) } }
            }
            dt { "Published" }
            dd { (readable_time(order.published_at())) }
            dt { "Ends" }
            dd { (order_end(order)) }
        }
    }
}

pub fn offers_table(offers: &[Offer], summary: Summary) -> Markup {
    html! {
        p.summary {
            (summary.yes()) " yes · " (summary.no()) " no · " (summary.unanswered()) " unanswered — "
            "findings: " (summary.findings()) ", slots open: " (summary.slots_open())
        }
        table.offers {
            thead {
                tr {
                    th { "Counterparty" }
                    th { "Answer" }
                    th { "Reason" }
                    th { "Offered" }
                    th { "Answered" }
                    th { "Looked" }
                    th { "Findings" }
                    th { "Slots open" }
                }
            }
            tbody {
                @for offer in offers {
                    tr {
                        td { a href=(counterparty_link(offer.counterparty())) { (offer.counterparty().as_str()) } }
                        @match offer.answered() {
                            Some(answered) => {
                                td { span.answer.(answered.answer().name()) { (answered.answer().name()) } }
                                td { (answered.reason().unwrap_or("")) }
                                td { (readable_time(offer.offered_at())) }
                                td { (readable_time(answered.at())) }
                            }
                            None => {
                                td { span.answer.none { "none" } }
                                td {}
                                td { (readable_time(offer.offered_at())) }
                                td {}
                            }
                        }
                        td {
                            @if let Some(looked) = offer.looked() {
                                (readable_time(looked.at()))
                                @if let Some(missed) = looked.missed() { ", missed " (missed) }
                            }
                        }
                        td { (offer.findings()) }
                        td { (offer.slots_open()) }
                    }
                }
            }
        }
    }
}

pub fn slots_table(slots: &[Slot]) -> Markup {
    html! {
        table.slots {
            thead {
                tr {
                    th { "Slot" }
                    th { "Holder" }
                    th { "State" }
                    th { "Reserved" }
                    th { "Closed" }
                    th { "Files" }
                }
            }
            tbody {
                @for slot in slots.iter().rev() {
                    tr {
                        td {
                            @match slot.finding() {
                                Some(finding) => a href=(format!("#finding-{}", finding.posted_seq().value())) { (slot.n()) },
                                None => (slot.n()),
                            }
                        }
                        td { a href=(counterparty_link(slot.holder())) { (slot.holder().as_str()) } }
                        td { (state_badge(slot.state().name())) }
                        td { (readable_time(slot.reserved_at())) }
                        td { (slot.end().map(|end| readable_time(end.at())).unwrap_or_default()) }
                        td.files {
                            @for file in slot.files() {
                                span { (file.name().as_str()) }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub fn cancel_button(order: &Order) -> Markup {
    html! {
        form.cancel method="post" action=(cancel_link(order.id())) {
            button type="submit" { "Cancel this order" }
        }
    }
}

pub fn publish_page(connection: &Connection, form: &PublishFormIn, note: Markup) -> Markup {
    let body = html! {
        section.list-head {
            h1 { "Publish an order" }
            (note)
        }
        (start_from(&AnswerKind::all().map(|kind| (kind, new_order_answering_link(kind)))))
        form.publish method="post" action=(publish_link()) {
            input type="hidden" name="id" value=(form.id);
            label {
                "Content, a JSON object, sent as typed"
                textarea name="content" rows="10" spellcheck="false" { (form.content) }
            }
            fieldset {
                legend { "Active" }
                label {
                    "for"
                    select name="active_for" {
                        @for quick in QuickDuration::all() {
                            option value=(quick.value()) selected[form.active_for == quick.value()] {
                                (quick.label())
                            }
                        }
                        option value="" selected[form.active_for.is_empty()] { "until the time below" }
                    }
                }
                label {
                    "until (UTC)"
                    input type="datetime-local" name="active_until" value=(form.active_until);
                }
            }
            button type="submit" { "Publish" }
        }
    };

    page("Publish an order", connection_status(connection), body)
}
