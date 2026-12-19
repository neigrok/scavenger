use std::cmp::Reverse;
use std::collections::BTreeSet;

use crate::thread::Post;

// a search as it is written, in Reddit's own way: words, and the community to keep to, as in
// "subreddit:dubai stroller service"
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    words: String,
    subreddit: Option<String>,
}

impl Query {
    pub fn new(written: &str) -> Self {
        let mut subreddit = None;
        let mut words = Vec::new();
        for word in written.split_whitespace() {
            match word.strip_prefix("subreddit:").filter(|name| !name.is_empty()) {
                Some(name) if subreddit.is_none() => {
                    subreddit = Some(name.trim_start_matches("r/").to_owned())
                }
                Some(_) | None => words.push(word),
            }
        }

        Self {
            words: words.join(" "),
            subreddit,
        }
    }

    pub fn words(&self) -> &str {
        &self.words
    }

    pub fn subreddit(&self) -> Option<&str> {
        self.subreddit.as_deref()
    }

    // how many of its words a title holds, whatever their case and the marks around them
    pub fn shared_with(&self, title: &str) -> usize {
        let lowered = |text: &str| {
            let words = text.split(|character: char| !character.is_alphanumeric());
            words.filter(|word| !word.is_empty()).map(str::to_lowercase).collect::<BTreeSet<_>>()
        };

        lowered(&self.words).intersection(&lowered(title)).count()
    }
}

// what one search found. Archives find every post that holds the words, newest first: the ones worth reading are
// titled with the words, so about the thing, and replied to, so more than a question
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Searched {
    query: Query,
    posts: Vec<Post>,
}

impl Searched {
    const FEWEST_REPLIES: u32 = 3;

    pub fn new(query: Query, posts: Vec<Post>) -> Self {
        Self { query, posts }
    }

    pub fn posts(&self) -> &[Post] {
        &self.posts
    }

    // the posts as counted again, where they were
    pub fn recounted(self, recounted: &[Post]) -> Self {
        let posts = self.posts.into_iter().map(|post| {
            let again = recounted.iter().find(|again| again.id() == post.id());
            match again {
                Some(again) => post.with_replies(again.replies()),
                None => post,
            }
        });

        Self {
            posts: posts.collect(),
            ..self
        }
    }

    // the posts worth reading, best first: titled with more of the words, then replied to more. None for adults
    pub fn ranked(&self) -> Vec<&Post> {
        let mut worth = self
            .posts
            .iter()
            .filter(|post| !post.adult() && post.replies() >= Self::FEWEST_REPLIES)
            .map(|post| (self.query.shared_with(post.title()), post))
            .filter(|(shared, _)| *shared > 0)
            .collect::<Vec<_>>();
        worth.sort_by_key(|(shared, post)| (Reverse(*shared), Reverse(post.replies())));

        worth.into_iter().map(|(_, post)| post).collect()
    }
}

// the threads to read of what the searches found: the best of each search before the second best of any, none twice
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortlist {
    posts: Vec<Post>,
}

impl Shortlist {
    // a few more than a report rests on, as some turn out to have no more to read than a question
    const MOST: usize = 8;

    pub fn new(searched: &[Searched]) -> Self {
        let ranked = searched.iter().map(Searched::ranked).collect::<Vec<_>>();
        let deepest = ranked.iter().map(Vec::len).max().unwrap_or_default();
        let by_rank =
            (0..deepest).flat_map(|rank| ranked.iter().filter_map(move |posts| posts.get(rank)));

        let mut seen = BTreeSet::new();
        let posts = by_rank
            .filter(|post| seen.insert(post.id().clone()))
            .take(Self::MOST)
            .map(|post| (*post).clone());

        Self {
            posts: posts.collect(),
        }
    }

    pub fn posts(&self) -> &[Post] {
        &self.posts
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;
    use crate::thread::{Message, RedditId};

    #[test]
    fn a_query_keeps_to_the_first_subreddit_it_names() {
        let queries = [
            "subreddit:dubai stroller  service",
            "stroller subreddit:r/dubai subreddit:uae",
            "stroller subreddit:",
            "big stroller",
        ]
        .map(|written| {
            let query = Query::new(written);
            (
                query.subreddit().map(str::to_owned),
                query.words().to_owned(),
            )
        });

        assert_eq!(
            queries,
            [
                (Some("dubai".to_owned()), "stroller service".to_owned()),
                (
                    Some("dubai".to_owned()),
                    "stroller subreddit:uae".to_owned()
                ),
                (None, "stroller subreddit:".to_owned()),
                (None, "big stroller".to_owned()),
            ]
        );
    }

    #[test]
    fn a_search_ranks_its_posts_by_the_words_their_titles_share_then_by_replies_counted_again() {
        let post = |id: &str, title: &str, adult: bool, replies: u32| {
            let said = Message::new(
                "john_doe",
                "How is it?",
                1,
                datetime!(2024-08-27 10:00 UTC),
                "https://www.reddit.com/r/a/",
            );
            Post::new(
                RedditId::new(id).unwrap(),
                "strollers",
                title,
                adult,
                replies,
                said,
            )
        };
        let found = vec![
            post("newest", "Which stroller?", false, 0),
            post("passing", "Moving to Dubai", false, 90),
            post("named", "Big Stroller: a year on", false, 0),
            post("fold", "Big stroller fold", false, 4),
            post("adult", "Big stroller", true, 50),
            post("quiet", "Big stroller", false, 2),
            post("busy", "Stroller wheels", false, 30),
        ];
        let recounted = [post("named", "", false, 12), post("newest", "", false, 8)];

        let searched = Searched::new(Query::new("big stroller"), found).recounted(&recounted);
        let ranked = searched.ranked().iter().map(|post| post.id().as_str()).collect::<Vec<_>>();

        assert_eq!(ranked, ["named", "fold", "busy", "newest"]);
    }

    #[test]
    fn the_shortlist_takes_the_best_of_each_search_in_turn_and_none_twice() {
        let post = |id: &str, title: &str| {
            let said = Message::new(
                "john_doe",
                "How is it?",
                1,
                datetime!(2024-08-27 10:00 UTC),
                "https://www.reddit.com/r/a/",
            );
            Post::new(
                RedditId::new(id).unwrap(),
                "strollers",
                title,
                false,
                10,
                said,
            )
        };
        let reviews = (1..=6).map(|number| post(&format!("review{number}"), "Big stroller review"));
        let recalls = [
            post("review1", "Big stroller review"),
            post("recall1", "Big stroller recall"),
        ]
        .into_iter()
        .chain((2..=6).map(|number| post(&format!("recall{number}"), "Big stroller recall")));

        let shortlist = Shortlist::new(&[
            Searched::new(Query::new("big stroller review"), reviews.collect()),
            Searched::new(Query::new("big stroller recall"), recalls.collect()),
        ]);
        let ids = shortlist.posts().iter().map(|post| post.id().as_str());

        assert_eq!(
            ids.collect::<Vec<_>>(),
            [
                "review1", "recall1", "review2", "recall2", "review3", "recall3", "review4",
                "recall4"
            ]
        );
    }
}
