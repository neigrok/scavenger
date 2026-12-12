use serde_json::Value;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::broker::Broker;
use crate::cast::{SOAK_FIRES_EVERY, SOAK_SEEKER};
use crate::errors::ContractError;
use crate::event_log::{ensure_no_gap, read_from_zero};
use crate::soak::orders::SoakOrder;
use crate::soak::sleeps::Sleeps;

pub struct Verdict {
    schedule: Uuid,
    orders: usize,
    unjudged: usize,
    power_log_since: Option<OffsetDateTime>,
    first_published: Option<OffsetDateTime>,
    last_published: Option<OffsetDateTime>,
    sleeps: usize,
    cancelled: usize,
    expired: usize,
    fire_times: usize,
    filled: usize,
    brief: usize,
    last_seq: usize,
    not_ended: Vec<String>,
    late: Vec<String>,
    misnamed: Vec<String>,
    missed: Vec<String>,
    unfilled: Vec<String>,
    gap: Option<String>,
}

pub fn judge(broker: &Broker, schedule: Uuid) -> Result<Verdict, ContractError> {
    let reader = broker.client(SOAK_SEEKER)?;
    let now = broker.clock("read the broker's clock")?;
    let sleeps = Sleeps::read()?;

    let events = read_from_zero(&reader)?;
    let orders = SoakOrder::read_series(&reader, schedule, &events)?;

    Ok(Verdict::new(schedule, &orders, &sleeps, &events, now))
}

impl Verdict {
    pub fn new(
        schedule: Uuid,
        orders: &[SoakOrder],
        sleeps: &Sleeps,
        events: &[Value],
        now: OffsetDateTime,
    ) -> Verdict {
        let minute = Duration::minutes(1);
        let fire_time = |at: OffsetDateTime| {
            let past_fire = at.unix_timestamp().rem_euclid(SOAK_FIRES_EVERY.whole_seconds());
            at - Duration::seconds(past_fire) - Duration::nanoseconds(i64::from(at.nanosecond()))
        };
        let run_id = |fire: OffsetDateTime| {
            Uuid::new_v5(&schedule, fire.unix_timestamp().to_string().as_bytes()).to_string()
        };

        let unjudged = match sleeps.since() {
            Some(since) => orders.iter().take_while(|order| order.published_at() < since).count(),
            None => 0,
        };
        let orders = &orders[unjudged..];
        let first_published = orders.first().map(SoakOrder::published_at);
        let last_published = orders.last().map(SoakOrder::published_at);
        let earlier = &orders[..orders.len().saturating_sub(1)];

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
            let logged = order.end_logged_at().unwrap_or(now);
            let awake = sleeps.awake_between(order.active_until(), logged);
            if awake <= minute {
                continue;
            }

            match order.end_logged_at() {
                Some(logged) => late.push(format!(
                    "order {} expired at {}, logged at {logged}, after {} s awake",
                    order.id(),
                    order.active_until(),
                    awake.whole_seconds(),
                )),
                None => late.push(format!(
                    "order {} expired at {}, not logged by {now}, after {} s awake",
                    order.id(),
                    order.active_until(),
                    awake.whole_seconds(),
                )),
            }
        }

        let mut misnamed = Vec::new();
        for order in orders {
            let fire = fire_time(order.published_at());
            let wanted = run_id(fire);
            if order.id() != wanted {
                misnamed.push(format!(
                    "order {} published {} is not the run of fire time {fire}, {wanted}",
                    order.id(),
                    order.published_at(),
                ));
            }
        }

        let mut fire_times = 0;
        let mut missed = Vec::new();
        let mut fire = first_published.map(fire_time);
        while let Some(due) = fire.filter(|due| *due <= now) {
            fire_times += 1;
            let ran = orders.iter().find(|order| fire_time(order.published_at()) >= due);
            let until = ran.map_or(now, SoakOrder::published_at);
            let awake = sleeps.awake_between(due, until);
            if awake > minute {
                missed.push(format!(
                    "fire time {due} had no run for {} s awake, until {until}",
                    awake.whole_seconds()
                ));
            }
            fire = Some(due + SOAK_FIRES_EVERY);
        }

        let mut filled = 0;
        let mut brief = 0;
        let mut unfilled = Vec::new();
        for order in earlier {
            if order.slot_states() == ["ready"] {
                filled += 1;
                continue;
            }

            let ended = order.ended_at().unwrap_or(order.active_until());
            let awake = sleeps.awake_between(order.published_at(), ended);
            if awake < minute {
                brief += 1;
                continue;
            }

            unfilled.push(format!(
                "order {} has slots {:?}, after {} s awake while active",
                order.id(),
                order.slot_states(),
                awake.whole_seconds(),
            ));
        }

        Verdict {
            schedule,
            orders: orders.len(),
            unjudged,
            power_log_since: sleeps.since(),
            first_published,
            last_published,
            sleeps: match (first_published, last_published) {
                (Some(first), Some(last)) => sleeps.count_between(first, last),
                _ => 0,
            },
            cancelled,
            expired,
            fire_times,
            filled,
            brief,
            last_seq: events.len(),
            not_ended,
            late,
            misnamed,
            missed,
            unfilled,
            gap: ensure_no_gap(events).err().map(|error| error.to_string()),
        }
    }

    pub fn kept(&self) -> bool {
        self.not_ended.is_empty()
            && self.late.is_empty()
            && self.misnamed.is_empty()
            && self.missed.is_empty()
            && self.unfilled.is_empty()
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
            "soak of schedule {}: {published}, through {} sleeps",
            self.schedule, self.sleeps
        )];
        if let Some(since) = self.power_log_since.filter(|_| self.unjudged > 0) {
            lines.push(format!(
                "        {} earlier orders go unjudged: this Mac's power log begins {since}",
                self.unjudged
            ));
        }

        let criteria = [
            (
                format!(
                    "every earlier order ended: {} cancelled by the next run, {} expired",
                    self.cancelled, self.expired
                ),
                &self.not_ended,
            ),
            (
                "every expiry was logged within a minute of awake time".to_string(),
                &self.late,
            ),
            (
                "every run is named by the latest fire time before it, so none caught up on missed ones"
                    .to_string(),
                &self.misnamed,
            ),
            (
                format!(
                    "no fire time went a minute of awake time without a run: {} fire times",
                    self.fire_times
                ),
                &self.missed,
            ),
            (
                format!(
                    "every earlier order was filled, one slot, ready: {} filled, {} active under a minute awake",
                    self.filled, self.brief
                ),
                &self.unfilled,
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
        published_at: OffsetDateTime,
        fire: OffsetDateTime,
        state: &str,
        ended_at: Option<OffsetDateTime>,
        end_logged_at: Option<OffsetDateTime>,
        slot_states: &[&str],
    ) -> SoakOrder {
        let id = Uuid::new_v5(&Uuid::nil(), fire.unix_timestamp().to_string().as_bytes());

        SoakOrder::new(
            id.to_string(),
            published_at,
            published_at + Duration::minutes(15),
            state.to_string(),
            ended_at,
            end_logged_at,
            slot_states.iter().map(|state| state.to_string()).collect(),
        )
    }

    #[test]
    fn an_expiry_may_be_logged_late_by_a_minute_of_awake_time_however_long_the_mac_slept() {
        let sleeps = Sleeps::parse(
            "2026-01-01 09:00:00 +0000 Assertions          \tPID 1 Created PreventUserIdleSystemSleep\n\
             2026-01-01 10:05:00 +0000 Sleep               \tEntering Sleep state\n\
             2026-01-01 10:40:00 +0000 Wake                \tWake from Deep Idle\n\
             2026-01-01 10:45:00 +0000 Sleep               \tEntering Sleep state\n\
             2026-01-01 11:20:00 +0000 Wake                \tWake from Deep Idle",
        );
        let orders = [
            order(
                datetime!(2026-01-01 10:00:00.2 UTC),
                datetime!(2026-01-01 10:00 UTC),
                "expired",
                Some(datetime!(2026-01-01 10:15:00.2 UTC)),
                Some(datetime!(2026-01-01 10:40:00.3 UTC)),
                &["ready"],
            ),
            order(
                datetime!(2026-01-01 10:40:00.3 UTC),
                datetime!(2026-01-01 10:40 UTC),
                "expired",
                Some(datetime!(2026-01-01 10:55:00.3 UTC)),
                Some(datetime!(2026-01-01 11:22:00.3 UTC)),
                &["ready"],
            ),
            order(
                datetime!(2026-01-01 11:20:00.5 UTC),
                datetime!(2026-01-01 11:20 UTC),
                "active",
                None,
                None,
                &["ready"],
            ),
        ];

        let verdict = Verdict::new(
            Uuid::nil(),
            &orders,
            &sleeps,
            &[],
            datetime!(2026-01-01 11:25 UTC),
        );

        assert_eq!(
            verdict.late,
            [
                "order f575864d-4a15-5811-b3dd-80315ed05fb6 expired at 2026-01-01 10:55:00.3 +00:00:00, \
              logged at 2026-01-01 11:22:00.3 +00:00:00, after 120 s awake"
            ]
        );
        assert_eq!(
            (
                verdict.expired,
                verdict.sleeps,
                verdict.fire_times,
                verdict.filled
            ),
            (2, 2, 9, 2)
        );
        assert!(verdict.missed.is_empty() && verdict.misnamed.is_empty());
    }

    #[test]
    fn a_run_named_by_an_older_fire_time_caught_up_and_a_fire_time_awake_without_a_run_was_missed()
    {
        let sleeps = Sleeps::parse(
            "2026-01-01 09:00:00 +0000 Assertions          \tPID 1 Created PreventUserIdleSystemSleep\n\
             2026-01-01 10:05:00 +0000 Sleep               \tEntering Sleep state\n\
             2026-01-01 10:42:00 +0000 Wake                \tWake from Deep Idle",
        );
        let orders = [
            order(
                datetime!(2026-01-01 10:00:00.2 UTC),
                datetime!(2026-01-01 10:00 UTC),
                "cancelled",
                Some(datetime!(2026-01-01 10:42:00.5 UTC)),
                Some(datetime!(2026-01-01 10:42:00.5 UTC)),
                &["ready"],
            ),
            order(
                datetime!(2026-01-01 10:42:00.5 UTC),
                datetime!(2026-01-01 10:40 UTC),
                "cancelled",
                Some(datetime!(2026-01-01 10:42:00.6 UTC)),
                Some(datetime!(2026-01-01 10:42:00.6 UTC)),
                &[],
            ),
            order(
                datetime!(2026-01-01 10:42:00.6 UTC),
                datetime!(2026-01-01 10:30 UTC),
                "cancelled",
                Some(datetime!(2026-01-01 11:10:00.2 UTC)),
                Some(datetime!(2026-01-01 11:10:00.2 UTC)),
                &[],
            ),
            order(
                datetime!(2026-01-01 11:10:00.2 UTC),
                datetime!(2026-01-01 11:10 UTC),
                "active",
                None,
                None,
                &[],
            ),
        ];

        let verdict = Verdict::new(
            Uuid::nil(),
            &orders,
            &sleeps,
            &[],
            datetime!(2026-01-01 11:12 UTC),
        );

        assert_eq!(
            verdict.misnamed,
            [
                "order dd72a3af-a627-5176-9619-61eada146849 published 2026-01-01 10:42:00.6 +00:00:00 \
              is not the run of fire time 2026-01-01 10:40:00.0 +00:00:00, \
              f575864d-4a15-5811-b3dd-80315ed05fb6"
            ]
        );
        assert_eq!(
            verdict.missed,
            [
                "fire time 2026-01-01 10:50:00.0 +00:00:00 had no run for 1200 s awake, \
                 until 2026-01-01 11:10:00.2 +00:00:00",
                "fire time 2026-01-01 11:00:00.0 +00:00:00 had no run for 600 s awake, \
                 until 2026-01-01 11:10:00.2 +00:00:00"
            ]
        );
        assert_eq!(
            verdict.unfilled,
            [
                "order dd72a3af-a627-5176-9619-61eada146849 has slots [], after 1679 s awake while active"
            ]
        );
        assert_eq!(
            (
                verdict.cancelled,
                verdict.fire_times,
                verdict.filled,
                verdict.brief
            ),
            (3, 8, 1, 1)
        );
    }
}
