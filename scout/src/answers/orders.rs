use counterparty::placing::port::BrokerError;
use serde_json::{Value, json};
use time::OffsetDateTime;

use crate::answers::answer::Answer;
use crate::answers::wording::{age, one_line, written_time};
use crate::domain::order::{Look, Order, OrderState, Source};

// how well an order was looked for: who looked and when, who couldn't, and who is still at it
pub struct OrderView<'a> {
    order: &'a Order,
    now: OffsetDateTime,
}

impl<'a> OrderView<'a> {
    pub fn new(order: &'a Order, now: OffsetDateTime) -> Self {
        Self { order, now }
    }

    pub fn heading(&self) -> String {
        let order = self.order;
        let content = serde_json::from_str::<Value>(order.content()).unwrap_or_default();
        let field = |name: &str| content.get(name).and_then(Value::as_str).unwrap_or_default();
        let state = match order.state() {
            OrderState::Unconfirmed => "sent, the broker's answer never came".to_owned(),
            OrderState::Active => {
                let left = (order.active_until() - self.now).as_seconds_f64() / 60.0;

                format!("open for {:.0} min more", left.max(0.0).ceil())
            }
            OrderState::Expired => format!("closed {}", age(order.active_until(), self.now)),
            OrderState::Cancelled => "cancelled".to_owned(),
            OrderState::NotHeld => {
                format!(
                    "THE BROKER DOESN'T HAVE IT: place it anew with `scout again {}`",
                    order.number()
                )
            }
        };
        let checked = match order.checked_at() {
            Some(at) => format!("asked {}", age(at, self.now)),
            None => "never asked".to_owned(),
        };

        format!(
            "{} {} \"{}\": {state}; {checked}",
            order.number(),
            field("answer"),
            one_line(field("want")),
        )
    }

    pub fn lines(&self) -> Vec<String> {
        let sources = self.order.sources();
        let is_open = self.order.is_open();
        let named = |words: &str, said: Vec<String>| {
            (!said.is_empty()).then(|| format!("  {words}: {}", said.join(", ")))
        };
        let names = |fits: fn(&Look) -> bool| {
            let fitting = sources.iter().filter(|source| fits(source.look()));

            fitting.map(|source| source.name().to_owned()).collect::<Vec<_>>()
        };
        let looked = sources.iter().filter_map(|source| match source.look() {
            Look::Looked { at } => Some(format!("{} {}", source.name(), age(*at, self.now))),
            Look::Asked | Look::NotForThis { .. } | Look::Looking | Look::Missed { .. } => None,
        });
        let missed = sources.iter().filter_map(|source| match source.look() {
            Look::Missed { what, at } => Some(format!(
                "  COULDN'T LOOK: {} {}: {}",
                source.name(),
                age(*at, self.now),
                one_line(what)
            )),
            Look::Asked | Look::NotForThis { .. } | Look::Looking | Look::Looked { .. } => None,
        });

        let looking = match is_open {
            true => "still looking",
            false => "NEVER FINISHED LOOKING",
        };
        let asked = match is_open {
            true => "no answer yet",
            false => "NEVER ANSWERED",
        };
        let nobody = (sources.is_empty() && self.order.state() == OrderState::Active)
            .then(|| "  NOBODY WAS ASKED: no source is registered at the broker".to_owned());

        [self.heading()]
            .into_iter()
            .chain(nobody)
            .chain(named("looked", looked.collect()))
            .chain(missed)
            .chain(named(looking, names(|look| matches!(look, Look::Looking))))
            .chain(named(asked, names(|look| matches!(look, Look::Asked))))
            .chain(named(
                "not for them",
                names(|look| matches!(look, Look::NotForThis { .. })),
            ))
            .collect()
    }

    pub fn json(&self) -> Value {
        let order = self.order;
        let content = serde_json::from_str::<Value>(order.content()).unwrap_or_default();

        json!({
            "id": order.number().to_string(),
            "state": order.state().name(),
            "content": content,
            "placed_at": written_time(order.placed_at()),
            "active_until": written_time(order.active_until()),
            "checked_at": order.checked_at().map(written_time),
            "all_looked": order.is_in(),
            "findings": order.findings_read(),
            "sources": order.sources().iter().map(Self::source).collect::<Vec<_>>(),
        })
    }

    fn source(source: &Source) -> Value {
        let (state, at, why) = match source.look() {
            Look::Asked => ("no_answer", None, None),
            Look::NotForThis { reason } => ("not_for_them", None, reason.as_ref()),
            Look::Looking => ("looking", None, None),
            Look::Looked { at } => ("looked", Some(*at), None),
            Look::Missed { what, at } => ("could_not_look", Some(*at), Some(what)),
        };

        json!({ "source": source.name(), "state": state, "at": at.map(written_time), "why": why })
    }

    // the line that keeps old news from passing for fresh
    pub fn trouble(trouble: Option<&BrokerError>) -> Option<String> {
        trouble.map(|error| {
            format!(
                "NOT CHECKED NOW: {error}. All below is as of the last time the broker was asked."
            )
        })
    }
}

// one order just placed or cancelled
pub fn told_order(order: &Order, now: OffsetDateTime) -> Answer {
    let view = OrderView::new(order, now);
    let closing = match order.is_open() {
        true => vec![format!("next: scout new {} --wait 90", order.number())],
        false => vec![format!("next: scout new {}", order.number())],
    };

    Answer::new(&order.number().to_string(), "order")
        .with_opening(vec![view.heading()])
        .with_closing(closing)
        .with_fact("order", view.json())
}

pub fn told_orders(orders: &[Order], trouble: Option<&BrokerError>, now: OffsetDateTime) -> Answer {
    let views = orders.iter().rev().map(|order| OrderView::new(order, now)).collect::<Vec<_>>();
    let none = orders.is_empty().then(|| "no orders yet; place one with `scout search`".to_owned());

    Answer::new("orders", "orders")
        .with_opening(OrderView::trouble(trouble).into_iter().chain(none).collect())
        .with_body(views.iter().map(OrderView::heading).collect())
        .with_fact("not_checked_now", json!(trouble.map(ToString::to_string)))
        .with_fact("orders", views.iter().map(OrderView::json).collect())
}
