use time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickDuration {
    TenMinutes,
    OneHour,
    OneDay,
    OneWeek,
}

impl QuickDuration {
    pub fn all() -> [QuickDuration; 4] {
        [
            QuickDuration::TenMinutes,
            QuickDuration::OneHour,
            QuickDuration::OneDay,
            QuickDuration::OneWeek,
        ]
    }

    pub fn parsed(value: &str) -> Option<QuickDuration> {
        Self::all().into_iter().find(|quick| quick.value() == value)
    }

    pub fn value(self) -> &'static str {
        match self {
            QuickDuration::TenMinutes => "10m",
            QuickDuration::OneHour => "1h",
            QuickDuration::OneDay => "1d",
            QuickDuration::OneWeek => "7d",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            QuickDuration::TenMinutes => "10 minutes",
            QuickDuration::OneHour => "1 hour",
            QuickDuration::OneDay => "1 day",
            QuickDuration::OneWeek => "7 days",
        }
    }

    pub fn duration(self) -> Duration {
        match self {
            QuickDuration::TenMinutes => Duration::minutes(10),
            QuickDuration::OneHour => Duration::hours(1),
            QuickDuration::OneDay => Duration::days(1),
            QuickDuration::OneWeek => Duration::days(7),
        }
    }
}
