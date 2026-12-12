use std::process::Command;

use time::macros::format_description;
use time::{Duration, OffsetDateTime};

use crate::errors::ContractError;

pub struct Sleeps {
    since: Option<OffsetDateTime>,
    spans: Vec<(OffsetDateTime, OffsetDateTime)>,
}

impl Sleeps {
    pub fn read() -> Result<Sleeps, ContractError> {
        let output = Command::new("pmset").args(["-g", "log"]).output().map_err(|error| {
            ContractError::Command {
                step: "read this Mac's sleeps".to_string(),
                command: "pmset -g log".to_string(),
                reason: format!("can't run: {error}"),
            }
        })?;

        Ok(Sleeps::parse(&String::from_utf8_lossy(&output.stdout)))
    }

    pub fn parse(log: &str) -> Sleeps {
        let stamp = format_description!(
            "[year]-[month]-[day] [hour]:[minute]:[second] [offset_hour sign:mandatory][offset_minute]"
        );

        let mut since = None;
        let mut spans = Vec::new();
        let mut asleep_since = None;
        for line in log.lines() {
            let Some((written, rest)) = line.split_at_checked(25) else {
                continue;
            };
            let Ok(at) = OffsetDateTime::parse(written, stamp) else {
                continue;
            };
            since.get_or_insert(at);

            match rest.split('\t').next().map(str::trim) {
                Some("Sleep") => {
                    asleep_since.get_or_insert(at);
                }
                Some("Wake") => {
                    if let Some(since) = asleep_since.take() {
                        spans.push((since, at));
                    }
                }
                _ => {}
            }
        }

        Sleeps { since, spans }
    }

    pub fn since(&self) -> Option<OffsetDateTime> {
        self.since
    }

    pub fn awake_between(&self, from: OffsetDateTime, to: OffsetDateTime) -> Duration {
        let asleep: Duration = self
            .spans
            .iter()
            .map(|(slept, woke)| (*woke).min(to) - (*slept).max(from))
            .filter(|overlap| overlap.is_positive())
            .sum();

        (to - from - asleep).max(Duration::ZERO)
    }

    pub fn count_between(&self, from: OffsetDateTime, to: OffsetDateTime) -> usize {
        self.spans.iter().filter(|(since, _)| from <= *since && *since <= to).count()
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    #[test]
    fn the_mac_sleeps_from_a_sleep_to_the_next_full_wake_through_dark_wakes() {
        let log = "\
2026-12-07 21:53:38 +0400 Sleep               \tEntering Sleep state due to 'Clamshell Sleep'
2026-12-07 21:53:41 +0400 Wake Requests       \t[process=dasd request=SleepService]
2026-12-07 22:08:46 +0400 DarkWake            \tDarkWake from Deep Idle [CDNP]
2026-12-07 22:09:16 +0400 Sleep               \tEntering Sleep state due to 'Sleep Service Back to Sleep'
2026-12-07 22:44:39 +0400 Wake                \tWake from Deep Idle [CDNVA] : due to lid
2026-12-07 22:50:00 +0400 Assertions          \tPID 932 Created PreventUserIdleSystemSleep";

        let sleeps = Sleeps::parse(log);

        let before_the_sleep = datetime!(2026-12-07 21:50 +4);
        let after_the_wake = datetime!(2026-12-07 22:50 +4);
        assert_eq!(
            sleeps.awake_between(before_the_sleep, after_the_wake),
            Duration::seconds(3 * 60 + 38 + 5 * 60 + 21)
        );
        assert_eq!(sleeps.since(), Some(datetime!(2026-12-07 21:53:38 +4)));
        assert_eq!(
            sleeps.count_between(datetime!(2026-12-07 0:00 UTC), after_the_wake),
            1
        );
    }
}
