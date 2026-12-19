use std::collections::BTreeSet;

use counterparty_domain::report::Inquiry;

use crate::video::{Found, Moment};

// what YouTube is searched for: the thing as the order names it, then what the questions call for, as the model wrote
// it. The thing comes first, so a search is made whatever the model writes
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Searches {
    queries: Vec<String>,
}

impl Searches {
    // each one is waited for, and the videos it brings are read
    const MOST: usize = 3;

    pub fn new(inquiry: &Inquiry, written: &[String]) -> Self {
        let mut seen = BTreeSet::new();
        let queries = [inquiry.about().to_owned()].into_iter().chain(written.iter().cloned());
        let queries = queries
            .map(|query| query.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|query| !query.is_empty() && seen.insert(query.to_lowercase()))
            .take(Self::MOST);

        Self {
            queries: queries.collect(),
        }
    }

    pub fn queries(&self) -> &[String] {
        &self.queries
    }
}

// the videos to watch of what the searches found: the first of each search before the second of any, none twice, no
// short and no stream, and none so long it is mostly not about the thing
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortlist {
    videos: Vec<Found>,
}

impl Shortlist {
    // each is read whole, so a report rests on this many at most
    const MOST: usize = 6;
    const SHORTEST: Moment = Moment::new(60);
    const LONGEST: Moment = Moment::new(60 * 60);

    pub fn new(searched: &[Vec<Found>]) -> Self {
        let deepest = searched.iter().map(Vec::len).max().unwrap_or_default();
        let by_rank =
            (0..deepest).flat_map(|rank| searched.iter().filter_map(move |found| found.get(rank)));

        let mut seen = BTreeSet::new();
        let videos = by_rank
            .filter(|found| {
                found
                    .length()
                    .is_some_and(|length| (Self::SHORTEST..=Self::LONGEST).contains(&length))
            })
            .filter(|found| seen.insert(found.id().clone()))
            .take(Self::MOST)
            .cloned();

        Self {
            videos: videos.collect(),
        }
    }

    pub fn videos(&self) -> &[Found] {
        &self.videos
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video::VideoId;

    #[test]
    fn the_thing_is_searched_first_and_the_written_searches_after_it_three_at_most_and_none_twice()
    {
        let inquiry = Inquiry::new("Big stroller", &["Was it recalled?".to_owned()]);
        let written = [
            " big  STROLLER ",
            "big stroller recall",
            "",
            "big stroller fold",
            "big stroller wheel",
        ];

        let searches = Searches::new(&inquiry, &written.map(str::to_owned));

        assert_eq!(
            searches.queries(),
            ["Big stroller", "big stroller recall", "big stroller fold"]
        );
    }

    #[test]
    fn the_shortlist_takes_the_searches_in_turn_and_passes_over_shorts_streams_long_talks_and_repeats()
     {
        let found = |id: &str, seconds: Option<u32>| {
            let id = VideoId::new(&format!("{id:A<11}")).unwrap();
            Found::new(id, "A review", "A channel", seconds.map(Moment::new), None)
        };
        let reviews = vec![
            found("review1", Some(600)),
            found("short", Some(40)),
            found("review2", Some(300)),
            found("review3", Some(300)),
            found("review4", Some(300)),
        ];
        let recalls = vec![
            found("review1", Some(600)),
            found("stream", None),
            found("podcast", Some(2 * 60 * 60)),
            found("recall1", Some(120)),
            found("recall2", Some(120)),
            found("recall3", Some(120)),
        ];

        let shortlist = Shortlist::new(&[reviews, recalls]);
        let ids = shortlist.videos().iter().map(|found| found.id().as_str().trim_end_matches('A'));

        assert_eq!(
            ids.collect::<Vec<_>>(),
            [
                "review1", "review2", "review3", "recall1", "review4", "recall2"
            ]
        );
    }
}
