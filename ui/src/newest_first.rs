use std::ops::RangeInclusive;

use counterparty::placing::port::Window;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewestFirst {
    upto: u64,
    total: u64,
    size: u64,
    newest: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewerPage {
    Newest,
    Upto(u64),
}

impl NewestFirst {
    pub fn new(upto: Option<u64>, total: u64, size: u64) -> Self {
        match upto {
            Some(upto) if upto > 0 && upto < total => Self {
                upto,
                total,
                size,
                newest: false,
            },
            Some(_) | None => Self {
                upto: total,
                total,
                size,
                newest: true,
            },
        }
    }

    pub fn total(&self) -> u64 {
        self.total
    }

    pub fn is_newest(&self) -> bool {
        self.newest
    }

    pub fn window(&self) -> Option<Window> {
        let from = self.upto.saturating_sub(self.size);
        if from == self.upto {
            return None;
        }

        Some(Window::new(from, self.upto - from))
    }

    pub fn shown(&self) -> Option<RangeInclusive<u64>> {
        let window = self.window()?;
        let newest = self.total - self.upto + 1;

        Some(newest..=newest + window.limit() - 1)
    }

    pub fn older(&self) -> Option<u64> {
        let from = self.upto.saturating_sub(self.size);
        if from == 0 {
            return None;
        }

        Some(from)
    }

    pub fn newer(&self) -> Option<NewerPage> {
        if self.newest {
            return None;
        }
        if self.upto + self.size >= self.total {
            return Some(NewerPage::Newest);
        }

        Some(NewerPage::Upto(self.upto + self.size))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_count_back_from_the_end_the_first_read_saw() {
        let newest = NewestFirst::new(None, 45, 20);
        let middle = NewestFirst::new(newest.older(), 48, 20);
        let oldest = NewestFirst::new(middle.older(), 48, 20);

        let windows = [newest.window(), middle.window(), oldest.window()];
        let shown = [newest.shown(), middle.shown(), oldest.shown()];
        let older = [newest.older(), middle.older(), oldest.older()];
        let newer = [newest.newer(), middle.newer(), oldest.newer()];

        assert_eq!(
            windows,
            [
                Some(Window::new(25, 20)),
                Some(Window::new(5, 20)),
                Some(Window::new(0, 5))
            ]
        );
        assert_eq!(shown, [Some(1..=20), Some(24..=43), Some(44..=48)]);
        assert_eq!(older, [Some(25), Some(5), None]);
        assert_eq!(
            newer,
            [None, Some(NewerPage::Upto(45)), Some(NewerPage::Upto(25))]
        );
    }

    #[test]
    fn a_page_reaching_the_end_leads_back_to_the_newest_and_an_empty_list_reads_nothing() {
        let near_end = NewestFirst::new(Some(40), 45, 20);
        let past_end = NewestFirst::new(Some(90), 45, 20);
        let at_start = NewestFirst::new(Some(0), 45, 20);
        let empty = NewestFirst::new(None, 0, 20);

        assert_eq!(near_end.newer(), Some(NewerPage::Newest));
        assert_eq!(past_end, NewestFirst::new(None, 45, 20));
        assert_eq!(at_start, NewestFirst::new(None, 45, 20));
        assert_eq!(
            (empty.window(), empty.shown(), empty.older()),
            (None, None, None)
        );
    }
}
