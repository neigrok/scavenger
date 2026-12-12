use time::{Date, Duration, Month, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CronUnit {
    Minute,
    Hour,
    DayOfMonth,
    Month,
    DayOfWeek,
}

impl CronUnit {
    pub fn name(self) -> &'static str {
        match self {
            CronUnit::Minute => "minute",
            CronUnit::Hour => "hour",
            CronUnit::DayOfMonth => "day-of-month",
            CronUnit::Month => "month",
            CronUnit::DayOfWeek => "day-of-week",
        }
    }

    pub fn min(self) -> u32 {
        match self {
            CronUnit::Minute | CronUnit::Hour | CronUnit::DayOfWeek => 0,
            CronUnit::DayOfMonth | CronUnit::Month => 1,
        }
    }

    pub fn max(self) -> u32 {
        match self {
            CronUnit::Minute => 59,
            CronUnit::Hour => 23,
            CronUnit::DayOfMonth => 31,
            CronUnit::Month => 12,
            CronUnit::DayOfWeek => 7,
        }
    }

    pub fn names(self) -> &'static [&'static str] {
        match self {
            CronUnit::Minute | CronUnit::Hour | CronUnit::DayOfMonth => &[],
            CronUnit::Month => &[
                "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
            ],
            CronUnit::DayOfWeek => &["sun", "mon", "tue", "wed", "thu", "fri", "sat"],
        }
    }

    pub fn value(self, text: &str) -> Result<u32, CronError> {
        let lowercase = text.to_ascii_lowercase();
        if let Some(index) = self.names().iter().position(|name| *name == lowercase) {
            return Ok(self.min() + index as u32);
        }

        if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(CronError::Unreadable {
                unit: self,
                text: text.to_string(),
            });
        }

        let value = text.parse::<u32>().unwrap_or(u32::MAX);
        if !(self.min()..=self.max()).contains(&value) {
            return Err(CronError::OutOfRange { unit: self, value });
        }

        Ok(value)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CronField {
    allowed: u64,
    any: bool,
}

impl CronField {
    pub fn parse(text: &str, unit: CronUnit) -> Result<CronField, CronError> {
        let mut allowed = 0u64;
        for item in text.split(',') {
            let (range, step_text) = match item.split_once('/') {
                Some((range, step)) => (range, Some(step)),
                None => (item, None),
            };

            let step = match step_text {
                None => 1,
                Some(step) => match step.parse::<u32>() {
                    Ok(0) => {
                        return Err(CronError::ZeroStep {
                            unit,
                            text: item.to_string(),
                        });
                    }
                    Ok(step) => step,
                    Err(_) => {
                        return Err(CronError::Unreadable {
                            unit,
                            text: item.to_string(),
                        });
                    }
                },
            };

            let (first, last) = match (range, range.split_once('-')) {
                ("*", _) => (unit.min(), unit.max()),
                (_, Some((first, last))) => (unit.value(first)?, unit.value(last)?),
                (_, None) if step_text.is_some() => (unit.value(range)?, unit.max()),
                (_, None) => {
                    let value = unit.value(range)?;
                    (value, value)
                }
            };
            if first > last {
                return Err(CronError::Backwards {
                    unit,
                    text: item.to_string(),
                });
            }

            for value in (first..=last).step_by(step as usize) {
                allowed |= 1 << value;
            }
        }

        if unit == CronUnit::DayOfWeek && allowed & (1 << 7) != 0 {
            allowed = (allowed & !(1 << 7)) | 1;
        }

        Ok(CronField {
            allowed,
            any: text.starts_with('*'),
        })
    }

    pub fn allows(self, value: u32) -> bool {
        self.allowed & (1 << value) != 0
    }

    pub fn any(self) -> bool {
        self.any
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cron {
    text: String,
    minutes: CronField,
    hours: CronField,
    days: CronField,
    months: CronField,
    weekdays: CronField,
}

impl Cron {
    pub fn parse(text: &str) -> Result<Cron, CronError> {
        let parts: Vec<&str> = text.split_ascii_whitespace().collect();
        let Ok([minutes, hours, days, months, weekdays]) = <[&str; 5]>::try_from(parts.as_slice())
        else {
            return Err(CronError::FieldCount(parts.len()));
        };

        Ok(Cron {
            text: text.to_string(),
            minutes: CronField::parse(minutes, CronUnit::Minute)?,
            hours: CronField::parse(hours, CronUnit::Hour)?,
            days: CronField::parse(days, CronUnit::DayOfMonth)?,
            months: CronField::parse(months, CronUnit::Month)?,
            weekdays: CronField::parse(weekdays, CronUnit::DayOfWeek)?,
        })
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn same_as(&self, other: &Cron) -> bool {
        let fields = [
            self.minutes,
            self.hours,
            self.days,
            self.months,
            self.weekdays,
        ];
        let other_fields = [
            other.minutes,
            other.hours,
            other.days,
            other.months,
            other.weekdays,
        ];

        fields == other_fields
    }

    pub fn next_after(&self, after: OffsetDateTime) -> Option<OffsetDateTime> {
        let utc = after.checked_to_offset(UtcOffset::UTC)?;
        let minute_start = PrimitiveDateTime::new(
            utc.date(),
            Time::from_hms(utc.hour(), utc.minute(), 0).ok()?,
        );
        let mut candidate = minute_start.checked_add(Duration::MINUTE)?;
        let last_year = candidate.year() + 8;

        while candidate.year() <= last_year {
            let date = candidate.date();
            if !self.months.allows(date.month() as u32) {
                let year_of_next_month = date.year() + i32::from(date.month() == Month::December);
                let first_of_next_month =
                    Date::from_calendar_date(year_of_next_month, date.month().next(), 1).ok()?;
                candidate = PrimitiveDateTime::new(first_of_next_month, Time::MIDNIGHT);
                continue;
            }

            let in_days = self.days.allows(date.day() as u32);
            let on_weekdays = self.weekdays.allows(date.weekday().number_days_from_sunday() as u32);
            let day_fires = match (self.days.any(), self.weekdays.any()) {
                (false, false) => in_days || on_weekdays,
                (true, _) | (_, true) => in_days && on_weekdays,
            };
            if !day_fires {
                candidate = PrimitiveDateTime::new(date.next_day()?, Time::MIDNIGHT);
                continue;
            }

            if !self.hours.allows(candidate.hour() as u32) {
                let hour_start =
                    PrimitiveDateTime::new(date, Time::from_hms(candidate.hour(), 0, 0).ok()?);
                candidate = hour_start.checked_add(Duration::HOUR)?;
                continue;
            }

            if !self.minutes.allows(candidate.minute() as u32) {
                candidate = candidate.checked_add(Duration::MINUTE)?;
                continue;
            }

            return Some(candidate.assume_utc());
        }

        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CronError {
    #[error("cron must have 5 fields, minute hour day-of-month month day-of-week, not {0}")]
    FieldCount(usize),
    #[error("cron's {} field can't be read from {text:?}", .unit.name())]
    Unreadable { unit: CronUnit, text: String },
    #[error("cron's {} must be {} to {}, not {value}", .unit.name(), .unit.min(), .unit.max())]
    OutOfRange { unit: CronUnit, value: u32 },
    #[error("cron's {} range {text:?} runs backwards", .unit.name())]
    Backwards { unit: CronUnit, text: String },
    #[error("cron's {} step can't be 0, as in {text:?}", .unit.name())]
    ZeroStep { unit: CronUnit, text: String },
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::{Cron, CronError, CronUnit};

    #[test]
    fn a_cron_reads_lists_ranges_steps_and_names_and_refuses_what_it_cannot_read() {
        let texts = [
            "0 9 * * 1-5",
            "0 9 * * MON-FRI",
            "*/15 * * * *",
            "0 0 1 jan,jul *",
            "0 9 * *",
            "61 * * * *",
            "* * * * mon-fry",
            "0 9-5 * * *",
            "*/0 * * * *",
        ];

        let parsed = texts.map(Cron::parse);

        let names_read_as_numbers =
            parsed[0].as_ref().unwrap().same_as(parsed[1].as_ref().unwrap());
        let read: Vec<Result<&str, CronError>> = parsed
            .iter()
            .map(|cron| cron.as_ref().map(Cron::text).map_err(CronError::clone))
            .collect();
        assert!(names_read_as_numbers);
        assert_eq!(
            read,
            [
                Ok("0 9 * * 1-5"),
                Ok("0 9 * * MON-FRI"),
                Ok("*/15 * * * *"),
                Ok("0 0 1 jan,jul *"),
                Err(CronError::FieldCount(4)),
                Err(CronError::OutOfRange {
                    unit: CronUnit::Minute,
                    value: 61
                }),
                Err(CronError::Unreadable {
                    unit: CronUnit::DayOfWeek,
                    text: "fry".to_string()
                }),
                Err(CronError::Backwards {
                    unit: CronUnit::Hour,
                    text: "9-5".to_string()
                }),
                Err(CronError::ZeroStep {
                    unit: CronUnit::Minute,
                    text: "*/0".to_string()
                }),
            ]
        );
    }

    #[test]
    fn a_cron_fires_at_the_next_minute_that_matches_and_a_day_matches_either_day_field_when_both_are_set()
     {
        let weekday_mornings = Cron::parse("30 9 * * mon-fri").unwrap();
        let quarter_hours = Cron::parse("*/15 * * * *").unwrap();
        let first_or_friday = Cron::parse("0 0 1 * 5").unwrap();
        let sundays = Cron::parse("0 12 * * 7").unwrap();
        let leap_day = Cron::parse("0 0 29 2 *").unwrap();
        let never = Cron::parse("0 0 30 2 *").unwrap();

        let fire_times = [
            weekday_mornings.next_after(datetime!(2026-01-02 9:30 UTC)),
            weekday_mornings.next_after(datetime!(2026-01-02 9:29:59.999 UTC)),
            quarter_hours.next_after(datetime!(2026-01-01 23:50 +01:00)),
            first_or_friday.next_after(datetime!(2026-01-02 0:00 UTC)),
            first_or_friday.next_after(datetime!(2026-01-23 0:00 UTC)),
            sundays.next_after(datetime!(2026-01-01 0:00 UTC)),
            leap_day.next_after(datetime!(2097-03-01 0:00 UTC)),
            never.next_after(datetime!(2026-01-01 0:00 UTC)),
        ];

        assert_eq!(
            fire_times,
            [
                Some(datetime!(2026-01-05 9:30 UTC)),
                Some(datetime!(2026-01-02 9:30 UTC)),
                Some(datetime!(2026-01-01 23:00 UTC)),
                Some(datetime!(2026-01-09 0:00 UTC)),
                Some(datetime!(2026-01-30 0:00 UTC)),
                Some(datetime!(2026-01-04 12:00 UTC)),
                Some(datetime!(2104-02-29 0:00 UTC)),
                None,
            ]
        );
    }
}
