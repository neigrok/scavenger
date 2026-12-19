use std::collections::BTreeSet;

use crate::thread::Found;

// the threads to read of what the searches found: the first of each search before the second of any, none twice,
// none for adults, and none so quiet that it is only a question
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortlist {
    threads: Vec<Found>,
}

impl Shortlist {
    // each is read, so a report rests on this many at most
    const MOST: usize = 6;
    const FEWEST_REPLIES: u32 = 3;

    pub fn new(searched: &[Vec<Found>]) -> Self {
        let deepest = searched.iter().map(Vec::len).max().unwrap_or_default();
        let by_rank =
            (0..deepest).flat_map(|rank| searched.iter().filter_map(move |found| found.get(rank)));

        let mut seen = BTreeSet::new();
        let threads = by_rank
            .filter(|found| found.replies() >= Self::FEWEST_REPLIES && !found.adult())
            .filter(|found| seen.insert(found.id().clone()))
            .take(Self::MOST)
            .cloned();

        Self {
            threads: threads.collect(),
        }
    }

    pub fn threads(&self) -> &[Found] {
        &self.threads
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::thread::ThreadId;

    #[test]
    fn the_shortlist_takes_the_searches_in_turn_and_passes_over_quiet_adult_and_repeated_threads() {
        let found = |id: &str, replies: u32, adult: bool| {
            Found::new(
                ThreadId::new(id).unwrap(),
                "strollers",
                "Big stroller?",
                replies,
                adult,
            )
        };
        let reviews = vec![
            found("review1", 40, false),
            found("quiet", 2, false),
            found("review2", 30, false),
            found("review3", 20, false),
            found("review4", 10, false),
        ];
        let recalls = vec![
            found("review1", 40, false),
            found("adult", 50, true),
            found("recall1", 3, false),
            found("recall2", 5, false),
            found("recall3", 5, false),
        ];

        let shortlist = Shortlist::new(&[reviews, recalls]);
        let ids = shortlist.threads().iter().map(|found| found.id().as_str());

        assert_eq!(
            ids.collect::<Vec<_>>(),
            [
                "review1", "review2", "recall1", "review3", "recall2", "review4"
            ]
        );
    }
}
