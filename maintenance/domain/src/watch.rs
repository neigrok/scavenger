use std::collections::BTreeMap;

use time::{Duration, OffsetDateTime};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Warning,
    Error,
}

// what the watch saw a service do
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sighting {
    Logged {
        service: String,
        level: Level,
        message: String,
        details: Option<String>,
    },
    // stopped on its own: a stop someone asked for is no trouble
    Died {
        service: String,
        exit_code: i64,
    },
    Started {
        service: String,
    },
    Unhealthy {
        service: String,
    },
    Healthy {
        service: String,
    },
}

// a kind of trouble, told at once, whose repeats are counted until its hour is out
#[derive(Clone, Debug, PartialEq, Eq)]
struct Fold {
    since: OffsetDateTime,
    repeats: u32,
    last: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Down {
    // died, and running again since, if it was started
    Died { up_since: Option<OffsetDateTime> },
    Unhealthy,
}

// keeps the operator aware of the services' troubles without flooding them: the first of a kind is told at once,
// its repeats in a line an hour, and a service down is told again once it is back
#[derive(Debug, Default)]
pub struct Watch {
    // by service, then what went wrong
    folds: BTreeMap<(String, String), Fold>,
    down: BTreeMap<String, Down>,
}

impl Watch {
    // a kind quiet for this long is told at once again
    const HOUR: Duration = Duration::hours(1);
    // a service that died is back once it runs this long
    const STEADY: Duration = Duration::minutes(2);
    // what a log line says past this many characters is cut
    const DETAILS: usize = 300;

    pub fn new() -> Self {
        Self::default()
    }

    // the lines to tell now
    pub fn saw(&mut self, sighting: Sighting, at: OffsetDateTime) -> Vec<String> {
        match sighting {
            Sighting::Logged {
                service,
                level,
                message,
                details,
            } => {
                let mark = match level {
                    Level::Warning => "⚠️",
                    Level::Error => "🛑",
                };
                let details =
                    details.map(|details| match details.chars().count() > Self::DETAILS {
                        true => format!(
                            "{}…",
                            details.chars().take(Self::DETAILS).collect::<String>()
                        ),
                        false => details,
                    });
                let line = match details {
                    Some(details) => format!("{mark} {service}: {message}: {details}"),
                    None => format!("{mark} {service}: {message}"),
                };

                self.fold(&service, &message, line, at)
            }
            Sighting::Died { service, exit_code } => {
                self.down.insert(service.clone(), Down::Died { up_since: None });
                let line = format!("🛑 {service} stopped on its own, with exit code {exit_code}");

                self.fold(&service, "stopped on its own", line, at)
            }
            Sighting::Started { service } => {
                if let Some(Down::Died { up_since }) = self.down.get_mut(&service) {
                    *up_since = Some(at);
                }

                Vec::new()
            }
            Sighting::Unhealthy { service } => {
                self.down.entry(service.clone()).or_insert(Down::Unhealthy);
                let line = format!("🛑 {service} is unhealthy");

                self.fold(&service, "unhealthy", line, at)
            }
            Sighting::Healthy { service } => match self.down.remove(&service) {
                Some(Down::Unhealthy | Down::Died { .. }) => {
                    vec![format!("✅ {service} is healthy again")]
                }
                None => Vec::new(),
            },
        }
    }

    // the lines whose time came: repeats folded once their hour is out, and services that died back to running
    pub fn due(&mut self, at: OffsetDateTime) -> Vec<String> {
        let mut lines = Vec::new();

        let steady = self.down.iter().filter_map(|(service, down)| match down {
            Down::Died {
                up_since: Some(since),
            } if at - *since >= Self::STEADY => Some(service.clone()),
            Down::Died { .. } | Down::Unhealthy => None,
        });
        let steady = steady.collect::<Vec<_>>();
        for service in steady {
            self.down.remove(&service);
            lines.push(format!("✅ {service} runs again"));
        }

        for ((service, what), fold) in &mut self.folds {
            if at - fold.since < Self::HOUR || fold.repeats == 0 {
                continue;
            }

            lines.push(format!(
                "{service}: {what}, {} times more in the last hour. The last time: {}",
                fold.repeats, fold.last
            ));
            fold.since = at;
            fold.repeats = 0;
        }
        self.folds.retain(|_, fold| at - fold.since < Self::HOUR);

        lines
    }

    fn fold(&mut self, service: &str, what: &str, line: String, at: OffsetDateTime) -> Vec<String> {
        let kind = (service.to_owned(), what.to_owned());

        match self.folds.get_mut(&kind) {
            Some(fold) => {
                fold.repeats += 1;
                fold.last = line;

                Vec::new()
            }
            None => {
                let fold = Fold {
                    since: at,
                    repeats: 0,
                    last: line.clone(),
                };
                self.folds.insert(kind, fold);

                vec![line]
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    fn failed(details: &str) -> Sighting {
        Sighting::Logged {
            service: "carswitch".to_owned(),
            level: Level::Warning,
            message: "the latest check failed".to_owned(),
            details: Some(details.to_owned()),
        }
    }

    #[test]
    fn a_trouble_is_told_at_once_its_repeats_once_an_hour_and_at_once_again_after_a_quiet_hour() {
        let mut watch = Watch::new();
        let nine = datetime!(2026-01-01 9:00 UTC);

        let first = watch.saw(failed("a captcha"), nine);
        let repeated = watch.saw(failed("a timeout"), nine + Duration::minutes(10));
        watch.saw(failed("a refusal"), nine + Duration::minutes(20));
        let before_the_hour = watch.due(nine + Duration::minutes(59));
        let at_the_hour = watch.due(nine + Duration::minutes(60));
        let quiet_hour = watch.due(nine + Duration::minutes(120));
        let after_quiet = watch.saw(failed("a captcha"), nine + Duration::minutes(121));

        assert_eq!(first, ["⚠️ carswitch: the latest check failed: a captcha"]);
        assert_eq!(repeated, Vec::<String>::new());
        assert_eq!(before_the_hour, Vec::<String>::new());
        assert_eq!(
            at_the_hour,
            [
                "carswitch: the latest check failed, 2 times more in the last hour. The last time: ⚠️ carswitch: the \
                 latest check failed: a refusal"
            ]
        );
        assert_eq!(quiet_hour, Vec::<String>::new());
        assert_eq!(
            after_quiet,
            ["⚠️ carswitch: the latest check failed: a captcha"]
        );
    }

    #[test]
    fn a_service_down_is_told_once_and_again_once_it_runs_steadily_or_is_healthy() {
        let mut watch = Watch::new();
        let nine = datetime!(2026-01-01 9:00 UTC);
        let started = |service: &str| Sighting::Started {
            service: service.to_owned(),
        };

        let died = watch.saw(
            Sighting::Died {
                service: "dubizzle".to_owned(),
                exit_code: 1,
            },
            nine,
        );
        watch.saw(started("dubizzle"), nine + Duration::seconds(5));
        let not_yet = watch.due(nine + Duration::minutes(1));
        let back = watch.due(nine + Duration::minutes(3));
        let unhealthy = watch.saw(
            Sighting::Unhealthy {
                service: "broker".to_owned(),
            },
            nine,
        );
        let healthy = watch.saw(
            Sighting::Healthy {
                service: "broker".to_owned(),
            },
            nine + Duration::minutes(5),
        );
        let healthy_again = watch.saw(
            Sighting::Healthy {
                service: "broker".to_owned(),
            },
            nine + Duration::minutes(6),
        );

        assert_eq!(died, ["🛑 dubizzle stopped on its own, with exit code 1"]);
        assert_eq!(not_yet, Vec::<String>::new());
        assert_eq!(back, ["✅ dubizzle runs again"]);
        assert_eq!(unhealthy, ["🛑 broker is unhealthy"]);
        assert_eq!(healthy, ["✅ broker is healthy again"]);
        assert_eq!(healthy_again, Vec::<String>::new());
    }
}
