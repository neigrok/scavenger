use broker_actions::store::Clock;
use time::OffsetDateTime;

pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> OffsetDateTime {
        let now = OffsetDateTime::now_utc();

        match now.replace_millisecond(now.millisecond()) {
            Ok(to_the_millisecond) => to_the_millisecond,
            Err(error) => unreachable!("a time's own millisecond is in range: {error}"),
        }
    }
}
