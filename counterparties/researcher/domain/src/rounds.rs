use time::{Duration, OffsetDateTime};

// a lookup some round asked for, as the broker has it: when it was asked, and whether every counterparty offered it is
// through with it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Asked {
    at: OffsetDateTime,
    is_in: bool,
}

impl Asked {
    pub fn new(at: OffsetDateTime, is_in: bool) -> Self {
        Self { at, is_in }
    }
}

// one round: which it is, and whether it has to conclude
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Round {
    number: u32,
    is_last: bool,
}

impl Round {
    pub fn new(number: u32, is_last: bool) -> Self {
        Self { number, is_last }
    }

    pub fn number(self) -> u32 {
        self.number
    }

    pub fn is_last(self) -> bool {
        self.is_last
    }
}

// what research does next
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    // what was asked for is still coming in, and is looked at again then
    Wait(OffsetDateTime),
    Round(Round),
}

// how far research went: each round reads what the rounds before it asked for, once it is all in or was waited for long
// enough, and the last concludes while its order is there to take the conclusion. A round that asks for nothing new is
// ready, and the next concludes at once
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rounds {
    done: u32,
    is_ready: bool,
}

impl Rounds {
    pub const LAST: u32 = 4;
    // how long what a round asked for is waited for at most
    const PATIENCE: Duration = Duration::minutes(3);
    // how often what was asked for is looked at while it comes in
    const GLANCE: Duration = Duration::seconds(20);
    // how long a last round takes at most, its delivery with it
    const CONCLUDING: Duration = Duration::minutes(4);

    pub fn new() -> Self {
        Self::default()
    }

    pub fn next(self, asked: &[Asked], now: OffsetDateTime, until: OffsetDateTime) -> Next {
        let concluding_at = until - Self::CONCLUDING;

        let awaited = asked.iter().filter(|asked| !asked.is_in);
        let awaited_until = awaited.map(|asked| asked.at + Self::PATIENCE).max();
        let waited_until = awaited_until.map(|awaited_until| awaited_until.min(concluding_at));
        if let Some(waited_until) = waited_until.filter(|waited_until| now < *waited_until) {
            return Next::Wait((now + Self::GLANCE).min(waited_until));
        }

        let number = self.done + 1;
        let has_time_for_more = now + Self::PATIENCE < concluding_at;

        Next::Round(Round::new(
            number,
            self.is_ready || number >= Self::LAST || !has_time_for_more,
        ))
    }

    // a round asked for more
    pub fn asked(self) -> Self {
        Self {
            done: self.done + 1,
            ..self
        }
    }

    // a round asked for nothing it hadn't asked before: there is nothing more to wait for
    pub fn ready(self) -> Self {
        Self {
            done: self.done + 1,
            is_ready: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    #[test]
    fn a_round_reads_what_was_asked_once_it_is_in_or_was_waited_for_three_minutes() {
        let asked_at = datetime!(2026-01-01 10:00 UTC);
        let until = datetime!(2026-01-01 11:00 UTC);
        let in_since = Asked::new(asked_at, true);
        let coming = Asked::new(asked_at, false);
        let second = Rounds::new().asked();

        let first = Rounds::new().next(&[], asked_at, until);
        let glancing = second.next(&[in_since, coming], datetime!(2026-01-01 10:01 UTC), until);
        let patient = second.next(&[coming], datetime!(2026-01-01 10:02:50 UTC), until);
        let all_in = second.next(&[in_since], datetime!(2026-01-01 10:00:30 UTC), until);
        let waited = second.next(&[coming], datetime!(2026-01-01 10:03 UTC), until);

        let more = Round::new(1, false);
        assert_eq!(first, Next::Round(more));
        assert_eq!(glancing, Next::Wait(datetime!(2026-01-01 10:01:20 UTC)));
        assert_eq!(patient, Next::Wait(datetime!(2026-01-01 10:03 UTC)));
        let second_round = Round::new(2, false);
        assert_eq!(all_in, Next::Round(second_round));
        assert_eq!(waited, Next::Round(second_round));
    }

    #[test]
    fn the_last_round_is_the_fourth_the_one_after_a_round_ready_or_the_one_with_no_time_left_for_more()
     {
        let now = datetime!(2026-01-01 10:00 UTC);
        let coming = Asked::new(datetime!(2026-01-01 9:59 UTC), false);
        let fourth = Rounds::new().asked().asked().asked();
        let after_ready = Rounds::new().asked().ready();

        let by_count = fourth.next(&[], now, datetime!(2026-01-01 11:00 UTC));
        let by_ready = after_ready.next(&[], now, datetime!(2026-01-01 11:00 UTC));
        let by_time = Rounds::new().next(&[], now, datetime!(2026-01-01 10:07 UTC));
        let cut_short = Rounds::new().asked().next(&[coming], now, datetime!(2026-01-01 10:04 UTC));

        let fourth_round = Round::new(4, true);
        assert_eq!(by_count, Next::Round(fourth_round));
        let third_round = Round::new(3, true);
        assert_eq!(by_ready, Next::Round(third_round));
        let first_round = Round::new(1, true);
        assert_eq!(by_time, Next::Round(first_round));
        let second_round = Round::new(2, true);
        assert_eq!(cut_short, Next::Round(second_round));
    }
}
