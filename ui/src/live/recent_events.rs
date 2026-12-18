use std::collections::VecDeque;

use counterparty::placing::ids::{LogId, Seq};
use counterparty::placing::log::{Cursor, EventPage, LoggedEvent};

pub struct RecentEvents {
    capacity: usize,
    starts: u64,
    cursor: Option<Cursor>,
    held_after: Seq,
    events: VecDeque<LoggedEvent>,
}

#[derive(Debug)]
pub enum Since {
    Events(Vec<LoggedEvent>),
    Missed,
}

impl RecentEvents {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            starts: 0,
            cursor: None,
            held_after: Seq::new(0),
            events: VecDeque::new(),
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn starts(&self) -> u64 {
        self.starts
    }

    pub fn cursor(&self) -> Option<&Cursor> {
        self.cursor.as_ref()
    }

    pub fn start(&mut self, cursor: Cursor) {
        self.starts += 1;
        self.held_after = cursor.after();
        self.cursor = Some(cursor);
        self.events.clear();
    }

    pub fn append(&mut self, page: EventPage) {
        let (events, cursor) = page.into_parts();
        let last = self.cursor.as_ref().map_or(self.held_after, Cursor::after);

        let fresh = events.into_iter().filter(|event| event.seq() > last);
        self.events.extend(fresh);
        while self.events.len() > self.capacity {
            let Some(dropped) = self.events.pop_front() else {
                unreachable!("a buffer over its capacity holds events");
            };
            self.held_after = dropped.seq();
        }

        self.cursor = Some(cursor);
    }

    pub fn since(&self, seq: Seq, log_id: &LogId, starts: u64) -> Since {
        let Some(cursor) = &self.cursor else {
            return Since::Events(Vec::new());
        };
        if cursor.log_id() != log_id || starts != self.starts || seq < self.held_after {
            return Since::Missed;
        }

        let after = self.events.iter().filter(|event| event.seq() > seq).cloned().collect();
        Since::Events(after)
    }
}

#[cfg(test)]
mod tests {
    use counterparty::placing::counterparties::{Counterparty, CounterpartyState};
    use counterparty::placing::ids::ClientId;
    use counterparty::placing::log::EventKind;
    use time::macros::datetime;

    use super::*;

    fn page(seqs: &[u64], log_id: &str) -> EventPage {
        let events = seqs
            .iter()
            .map(|seq| {
                let kind = EventKind::CounterpartyUnregistered(Counterparty::new(
                    ClientId::new("jane".to_string()),
                    "Counterparty one".to_string(),
                    None,
                    datetime!(2026-01-01 09:00 UTC),
                    CounterpartyState::Unregistered,
                ));
                LoggedEvent::new(Seq::new(*seq), datetime!(2026-01-01 10:00 UTC), kind)
            })
            .collect();
        let next_after = seqs.last().copied().unwrap_or(0);

        EventPage::new(
            events,
            Cursor::new(Seq::new(next_after), LogId::new(log_id.to_string())),
        )
    }

    fn seqs(since: Since) -> Option<Vec<u64>> {
        match since {
            Since::Events(events) => Some(events.iter().map(|event| event.seq().value()).collect()),
            Since::Missed => None,
        }
    }

    #[test]
    fn holds_the_latest_events_once_each_and_says_when_a_reader_fell_behind_them() {
        let big_log = LogId::new("big-log".to_string());
        let mut recent = RecentEvents::new(3);
        let before_start = recent.since(Seq::new(5), &big_log, 0);

        recent.start(Cursor::new(Seq::new(10), big_log.clone()));
        recent.append(page(&[11, 12], "big-log"));
        recent.append(page(&[12, 13], "big-log"));
        let held = recent.since(Seq::new(10), &big_log, 1);
        recent.append(page(&[14], "big-log"));

        assert_eq!(seqs(before_start), Some(vec![]));
        assert_eq!(seqs(held), Some(vec![11, 12, 13]));
        assert_eq!(
            seqs(recent.since(Seq::new(11), &big_log, 1)),
            Some(vec![12, 13, 14])
        );
        assert_eq!(seqs(recent.since(Seq::new(10), &big_log, 1)), None);
        assert_eq!(recent.cursor(), Some(&Cursor::new(Seq::new(14), big_log)));
    }

    #[test]
    fn a_reader_from_before_a_restart_or_of_another_log_missed_what_changed() {
        let big_log = LogId::new("big-log".to_string());
        let new_log = LogId::new("new-log".to_string());
        let mut recent = RecentEvents::new(3);
        recent.start(Cursor::new(Seq::new(10), big_log.clone()));
        recent.append(page(&[11], "big-log"));

        recent.start(Cursor::new(Seq::new(5), big_log.clone()));
        recent.append(page(&[6], "big-log"));
        let read_before_the_restart = recent.since(Seq::new(11), &big_log, 1);
        let read_after_the_restart = recent.since(Seq::new(5), &big_log, 2);

        recent.start(Cursor::new(Seq::new(2), new_log.clone()));
        recent.append(page(&[3], "new-log"));

        assert_eq!(seqs(read_before_the_restart), None);
        assert_eq!(seqs(read_after_the_restart), Some(vec![6]));
        assert_eq!(seqs(recent.since(Seq::new(6), &big_log, 3)), None);
        assert_eq!(seqs(recent.since(Seq::new(2), &new_log, 3)), Some(vec![3]));
        assert_eq!(seqs(recent.since(Seq::new(1), &new_log, 3)), None);
    }
}
