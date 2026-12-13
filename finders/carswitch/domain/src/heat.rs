use time::{Duration, OffsetDateTime, UtcOffset};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heat {
    Hot,
    Cold,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeatRow {
    heat: Heat,
    signal: HeatSignal,
}

impl HeatRow {
    pub fn new(heat: Heat, signal: HeatSignal) -> Self {
        Self { heat, signal }
    }

    pub fn heat(&self) -> Heat {
        self.heat
    }

    pub fn signal(&self) -> &HeatSignal {
        &self.signal
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeatSignal {
    DeliveredWithin(Duration),
    NearMissOnPrice(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DayWindow {
    from: u8,
    until: u8,
}

impl DayWindow {
    pub fn new(from: u8, until: u8) -> Self {
        Self { from, until }
    }

    pub fn covers(&self, now: OffsetDateTime) -> bool {
        let hour = now.to_offset(offset_of(4)).hour();

        (self.from..self.until).contains(&hour)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeatRules {
    rows: Vec<HeatRow>,
    hot_by_day: Duration,
    hot_by_night: Duration,
    cold: Duration,
    day: DayWindow,
}

impl Default for HeatRules {
    fn default() -> Self {
        Self::new(
            vec![
                HeatRow::new(Heat::Hot, HeatSignal::DeliveredWithin(Duration::hours(48))),
                HeatRow::new(Heat::Hot, HeatSignal::NearMissOnPrice(10)),
            ],
            Duration::hours(2),
            Duration::hours(4),
            Duration::hours(24),
            DayWindow::new(8, 22),
        )
    }
}

impl HeatRules {
    pub fn new(
        rows: Vec<HeatRow>,
        hot_by_day: Duration,
        hot_by_night: Duration,
        cold: Duration,
        day: DayWindow,
    ) -> Self {
        Self {
            rows,
            hot_by_day,
            hot_by_night,
            cold,
            day,
        }
    }

    pub fn heat(
        &self,
        delivered_at: Option<OffsetDateTime>,
        near_miss: bool,
        now: OffsetDateTime,
    ) -> Heat {
        for row in &self.rows {
            let matches = match row.signal() {
                HeatSignal::DeliveredWithin(window) => {
                    delivered_at.is_some_and(|at| now - at <= *window)
                }
                HeatSignal::NearMissOnPrice(_) => near_miss,
            };

            if matches {
                return row.heat();
            }
        }

        Heat::Cold
    }

    pub fn delivered_window(&self) -> Option<Duration> {
        self.rows.iter().find_map(|row| match row.signal() {
            HeatSignal::DeliveredWithin(window) => Some(*window),
            HeatSignal::NearMissOnPrice(_) => None,
        })
    }

    pub fn near_miss_tolerance(&self) -> Option<u8> {
        self.rows.iter().find_map(|row| match row.signal() {
            HeatSignal::NearMissOnPrice(tolerance) => Some(*tolerance),
            HeatSignal::DeliveredWithin(_) => None,
        })
    }

    pub fn due(&self, heat: Heat, last_read: OffsetDateTime, now: OffsetDateTime) -> bool {
        now - last_read >= self.interval(heat, now)
    }

    pub fn interval(&self, heat: Heat, now: OffsetDateTime) -> Duration {
        match heat {
            Heat::Cold => self.cold,
            Heat::Hot if self.day.covers(now) => self.hot_by_day,
            Heat::Hot => self.hot_by_night,
        }
    }
}

fn offset_of(hours: i8) -> UtcOffset {
    UtcOffset::from_hms(hours, 0, 0).unwrap_or(UtcOffset::UTC)
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    fn dubai_morning() -> OffsetDateTime {
        datetime!(2026-12-13 09:00 +04:00)
    }

    fn dubai_night() -> OffsetDateTime {
        datetime!(2026-12-13 23:00 +04:00)
    }

    #[test]
    fn a_delivery_within_two_days_makes_an_ad_hot() {
        let rules = HeatRules::default();
        let now = dubai_morning();

        let heat = rules.heat(Some(now - Duration::hours(47)), false, now);

        assert_eq!(heat, Heat::Hot);
    }

    #[test]
    fn an_old_delivery_leaves_an_ad_cold() {
        let rules = HeatRules::default();
        let now = dubai_morning();

        let heat = rules.heat(Some(now - Duration::hours(49)), false, now);

        assert_eq!(heat, Heat::Cold);
    }

    #[test]
    fn a_near_miss_on_price_makes_an_ad_hot() {
        let rules = HeatRules::default();

        assert_eq!(rules.heat(None, true, dubai_morning()), Heat::Hot);
        assert_eq!(rules.near_miss_tolerance(), Some(10));
    }

    #[test]
    fn a_hot_ad_is_due_sooner_by_day_than_by_night() {
        let rules = HeatRules::default();

        assert!(rules.due(
            Heat::Hot,
            dubai_morning() - Duration::hours(2),
            dubai_morning()
        ));
        assert!(!rules.due(Heat::Hot, dubai_night() - Duration::hours(2), dubai_night()));
        assert!(rules.due(Heat::Hot, dubai_night() - Duration::hours(4), dubai_night()));
        assert!(rules.due(
            Heat::Cold,
            dubai_night() - Duration::hours(24),
            dubai_night()
        ));
    }
}
