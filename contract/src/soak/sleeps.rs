use std::process::Command;

use time::OffsetDateTime;
use time::macros::format_description;

use crate::errors::ContractError;

pub struct Sleeps {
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

        let mut spans = Vec::new();
        let mut asleep_since = None;
        for line in log.lines() {
            let Some((written, rest)) = line.split_at_checked(25) else {
                continue;
            };
            let Ok(at) = OffsetDateTime::parse(written, stamp) else {
                continue;
            };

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

        Sleeps { spans }
    }

    pub fn awake_from(&self, at: OffsetDateTime) -> OffsetDateTime {
        let asleep = self.spans.iter().find(|(since, woke)| *since <= at && at < *woke);

        asleep.map_or(at, |(_, woke)| *woke)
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

        let asleep_at = datetime!(2026-12-07 18:10 UTC);
        let awake_at = datetime!(2026-12-07 18:50 UTC);
        assert_eq!(
            sleeps.awake_from(asleep_at),
            datetime!(2026-12-07 22:44:39 +4)
        );
        assert_eq!(sleeps.awake_from(awake_at), awake_at);
        assert_eq!(
            sleeps.count_between(datetime!(2026-12-07 0:00 UTC), awake_at),
            1
        );
    }
}
