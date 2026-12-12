use std::collections::BTreeMap;

use serde_json::Value;
use time::{Duration, OffsetDateTime};

use crate::broker::Client;
use crate::cast::SOAK_SCHEDULE;
use crate::errors::ContractError;
use crate::event_log::{ensure_no_gap, read_from_zero};
use crate::soak::orders::SoakOrder;
use crate::soak::sleeps::Sleeps;

pub struct Verdict {
    orders: usize,
    first_published: Option<OffsetDateTime>,
    last_published: Option<OffsetDateTime>,
    sleeps: usize,
    cancelled: usize,
    expired: usize,
    ready_slots: usize,
    last_seq: usize,
    not_ended: Vec<String>,
    late: Vec<String>,
    bursts: Vec<String>,
    unready: Vec<String>,
    gap: Option<String>,
}

pub fn judge(reader: &Client) -> Result<Verdict, ContractError> {
    let events = read_from_zero(reader)?;
    let sleeps = Sleeps::read()?;
    let orders = SoakOrder::read_series(reader, SOAK_SCHEDULE, &events)?;

    Ok(Verdict::new(&orders, &sleeps, &events))
}

impl Verdict {
    pub fn new(orders: &[SoakOrder], sleeps: &Sleeps, events: &[Value]) -> Verdict {
        let first_published = orders.first().map(SoakOrder::published_at);
        let last_published = orders.last().map(SoakOrder::published_at);

        let mut cancelled = 0;
        let mut expired = 0;
        let mut not_ended = Vec::new();
        for (order, next) in orders.iter().zip(orders.iter().skip(1)) {
            match order.state() {
                "cancelled" if order.ended_at() == Some(next.published_at()) => cancelled += 1,
                "expired" if order.ended_at() == Some(order.active_until()) => expired += 1,
                state => not_ended.push(format!(
                    "order {} published {} is {state}, ended at {:?}, the next published {}",
                    order.id(),
                    order.published_at(),
                    order.ended_at(),
                    next.published_at(),
                )),
            }
        }

        let mut late = Vec::new();
        for order in orders.iter().filter(|order| order.state() == "expired") {
            let due = sleeps.awake_from(order.active_until());
            match order.end_logged_at() {
                Some(logged) if logged <= due + Duration::minutes(1) => {}
                logged => late.push(format!(
                    "order {} due {} (awake from {due}) ended in the log at {logged:?}",
                    order.id(),
                    order.active_until(),
                )),
            }
        }

        let mut runs_by_window: BTreeMap<i64, Vec<OffsetDateTime>> = BTreeMap::new();
        for order in orders {
            let window = order.published_at().unix_timestamp().div_euclid(600);
            runs_by_window.entry(window).or_default().push(order.published_at());
        }
        let bursts = runs_by_window
            .values()
            .filter(|runs| runs.len() > 1)
            .map(|runs| format!("{} runs in one fire window: {runs:?}", runs.len()))
            .collect();

        let earlier = &orders[..orders.len().saturating_sub(1)];
        let mut ready_slots = 0;
        let mut unready = Vec::new();
        for order in earlier {
            for (position, state) in order.slot_states().iter().enumerate() {
                match state.as_str() {
                    "ready" => ready_slots += 1,
                    other => unready.push(format!(
                        "order {} slot {} is {other}",
                        order.id(),
                        position + 1
                    )),
                }
            }
        }

        Verdict {
            orders: orders.len(),
            first_published,
            last_published,
            sleeps: match (first_published, last_published) {
                (Some(first), Some(last)) => sleeps.count_between(first, last),
                _ => 0,
            },
            cancelled,
            expired,
            ready_slots,
            last_seq: events.len(),
            not_ended,
            late,
            bursts,
            unready,
            gap: ensure_no_gap(events).err().map(|error| error.to_string()),
        }
    }

    pub fn kept(&self) -> bool {
        self.not_ended.is_empty()
            && self.late.is_empty()
            && self.bursts.is_empty()
            && self.unready.is_empty()
            && self.gap.is_none()
    }

    pub fn report(&self) -> Vec<String> {
        let mark = |problems: &[String]| {
            if problems.is_empty() {
                "kept  "
            } else {
                "BROKEN"
            }
        };
        let gap: Vec<String> = self.gap.iter().cloned().collect();

        let published = match (self.first_published, self.last_published) {
            (Some(first), Some(last)) => {
                format!("{} orders published {first} to {last}", self.orders)
            }
            _ => "no orders yet".to_string(),
        };
        let mut lines = vec![format!(
            "soak of schedule {SOAK_SCHEDULE}: {published}, through {} sleeps",
            self.sleeps
        )];
        let criteria = [
            (
                format!(
                    "every earlier order ended: {} cancelled by the next run, {} expired",
                    self.cancelled, self.expired
                ),
                &self.not_ended,
            ),
            (
                "no order ended more than a minute after its active_until, or the wake after it"
                    .to_string(),
                &self.late,
            ),
            (
                "no burst: at most one run in each ten-minute fire window".to_string(),
                &self.bursts,
            ),
            (
                format!("every reserved slot is ready: {} slots", self.ready_slots),
                &self.unready,
            ),
            (
                format!("the log runs from seq 1 to {} with no gap", self.last_seq),
                &gap,
            ),
        ];
        for (criterion, problems) in criteria {
            lines.push(format!("{}  {criterion}", mark(problems)));
            lines.extend(problems.iter().map(|problem| format!("          {problem}")));
        }

        lines
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    fn order(
        id: &str,
        published_at: OffsetDateTime,
        state: &str,
        ended_at: Option<OffsetDateTime>,
        end_logged_at: Option<OffsetDateTime>,
    ) -> SoakOrder {
        SoakOrder::new(
            id.to_string(),
            published_at,
            published_at + Duration::minutes(15),
            state.to_string(),
            ended_at,
            end_logged_at,
            vec!["ready".to_string()],
        )
    }

    #[test]
    fn an_order_due_while_the_mac_slept_may_end_a_minute_after_the_wake_but_not_later_while_awake()
    {
        let sleeps = Sleeps::parse(
            "2026-01-01 10:20:00 +0000 Sleep               \tEntering Sleep state\n\
             2026-01-01 11:00:00 +0000 Wake                \tWake from Deep Idle",
        );
        let orders = [
            order(
                "cancelled-by-next",
                datetime!(2026-01-01 10:00 UTC),
                "cancelled",
                Some(datetime!(2026-01-01 10:10 UTC)),
                Some(datetime!(2026-01-01 10:10 UTC)),
            ),
            order(
                "due-asleep",
                datetime!(2026-01-01 10:10 UTC),
                "expired",
                Some(datetime!(2026-01-01 10:25 UTC)),
                Some(datetime!(2026-01-01 11:00:30 UTC)),
            ),
            order(
                "due-awake",
                datetime!(2026-01-01 11:00:05 UTC),
                "expired",
                Some(datetime!(2026-01-01 11:15:05 UTC)),
                Some(datetime!(2026-01-01 11:17:05 UTC)),
            ),
            order(
                "latest",
                datetime!(2026-01-01 11:20 UTC),
                "active",
                None,
                None,
            ),
        ];

        let verdict = Verdict::new(&orders, &sleeps, &[]);

        assert_eq!(
            verdict.late,
            ["order due-awake due 2026-01-01 11:15:05.0 +00:00:00 \
                 (awake from 2026-01-01 11:15:05.0 +00:00:00) \
                 ended in the log at Some(2026-01-01 11:17:05.0 +00:00:00)"]
        );
        assert_eq!(
            (verdict.cancelled, verdict.expired, verdict.sleeps),
            (1, 2, 1)
        );
        assert!(
            verdict.not_ended.is_empty() && verdict.bursts.is_empty() && verdict.unready.is_empty()
        );
    }

    #[test]
    fn two_runs_in_one_fire_window_are_a_burst() {
        let orders = [
            order(
                "missed-run",
                datetime!(2026-01-01 11:00:01 UTC),
                "cancelled",
                Some(datetime!(2026-01-01 11:00:02 UTC)),
                Some(datetime!(2026-01-01 11:00:02 UTC)),
            ),
            order(
                "again",
                datetime!(2026-01-01 11:00:02 UTC),
                "active",
                None,
                None,
            ),
        ];

        let verdict = Verdict::new(&orders, &Sleeps::parse(""), &[]);

        assert_eq!(
            verdict.bursts,
            [
                "2 runs in one fire window: [2026-01-01 11:00:01.0 +00:00:00, 2026-01-01 11:00:02.0 +00:00:00]"
            ]
        );
        assert!(!verdict.kept());
    }
}
