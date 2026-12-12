use std::collections::VecDeque;

use crate::broker::ids::{LogId, Seq};
use crate::broker::log::{Cursor, EventPage, LoggedEvent};

pub struct RecentEvents {
    capacity: usize,
    era: u64,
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
            era: 0,
            cursor: None,
            held_after: Seq::new(0),
            events: VecDeque::new(),
        }
    }

    pub fn era(&self) -> u64 {
        self.era
    }

    pub fn cursor(&self) -> Option<&Cursor> {
        self.cursor.as_ref()
    }

    pub fn start(&mut self, end: Seq) {
        self.cursor = Some(Cursor::new(end, None));
        self.held_after = end;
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

    pub fn restart(&mut self, end: Seq, log_id: LogId) {
        self.era += 1;
        self.cursor = Some(Cursor::new(end, Some(log_id)));
        self.held_after = end;
        self.events.clear();
    }

    pub fn since(&self, seq: Seq, era: u64) -> Since {
        if era != self.era {
            return Since::Missed;
        }
        if self.cursor.is_none() {
            return Since::Events(Vec::new());
        }
        if seq < self.held_after {
            return Since::Missed;
        }

        let after = self.events.iter().filter(|event| event.seq() > seq).cloned().collect();
        Since::Events(after)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::broker::log::EventKind;

    fn page(seqs: &[u64], next_after: u64) -> EventPage {
        let events = seqs
            .iter()
            .map(|seq| {
                LoggedEvent::new(
                    Seq::new(*seq),
                    EventKind::Other("order.published".to_string()),
                )
            })
            .collect();
        let cursor = Cursor::new(
            Seq::new(next_after),
            Some(LogId::new("big-log".to_string())),
        );

        EventPage::new(events, cursor)
    }

    fn seqs(since: Since) -> Option<Vec<u64>> {
        match since {
            Since::Events(events) => Some(events.iter().map(|event| event.seq().value()).collect()),
            Since::Missed => None,
        }
    }

    #[test]
    fn holds_the_latest_events_once_each_and_says_when_a_reader_fell_behind_them() {
        let mut recent = RecentEvents::new(3);
        let before_start = recent.since(Seq::new(5), 0);

        recent.start(Seq::new(10));
        recent.append(page(&[11, 12], 12));
        recent.append(page(&[12, 13], 13));
        let held = recent.since(Seq::new(10), 0);
        recent.append(page(&[14], 14));

        assert_eq!(seqs(before_start), Some(vec![]));
        assert_eq!(seqs(held), Some(vec![11, 12, 13]));
        assert_eq!(seqs(recent.since(Seq::new(11), 0)), Some(vec![12, 13, 14]));
        assert_eq!(seqs(recent.since(Seq::new(10), 0)), None);
        assert_eq!(
            recent.cursor(),
            Some(&Cursor::new(
                Seq::new(14),
                Some(LogId::new("big-log".to_string()))
            ))
        );
    }

    #[test]
    fn a_log_it_wasnt_reading_starts_a_new_era_that_older_readers_missed() {
        let mut recent = RecentEvents::new(3);
        recent.start(Seq::new(10));
        recent.append(page(&[11], 11));

        recent.restart(Seq::new(2), LogId::new("new-log".to_string()));
        recent.append(page(&[3], 3));

        assert_eq!(seqs(recent.since(Seq::new(11), 0)), None);
        assert_eq!(seqs(recent.since(Seq::new(2), 1)), Some(vec![3]));
        assert_eq!(seqs(recent.since(Seq::new(1), 1)), None);
    }
}
