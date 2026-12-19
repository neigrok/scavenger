use async_trait::async_trait;
use reddit_actions::reddit::{Reddit, RedditError};
use reddit_domain::search::Query;
use reddit_domain::thread::{Post, Reply};
use tracing::info;

// one archive, and another when it fails: neither promises to be up, and each can do what the other can't
pub struct Fallback<'a> {
    first: &'a dyn Reddit,
    then: &'a dyn Reddit,
}

impl<'a> Fallback<'a> {
    pub fn new(first: &'a dyn Reddit, then: &'a dyn Reddit) -> Self {
        Self { first, then }
    }
}

#[async_trait]
impl Reddit for Fallback<'_> {
    async fn search(&self, query: &Query) -> Result<Vec<Post>, RedditError> {
        let first = match self.first.search(query).await {
            Ok(posts) => return Ok(posts),
            Err(error) => error,
        };
        info!(%first, "searching the other archive");

        match self.then.search(query).await {
            Ok(posts) => Ok(posts),
            Err(then) => Err(RedditError::new(&format!("{first}, then {then}"))),
        }
    }

    async fn recount(&self, posts: &[Post]) -> Result<Vec<Post>, RedditError> {
        let first = match self.first.recount(posts).await {
            Ok(posts) => return Ok(posts),
            Err(error) => error,
        };
        info!(%first, "counting on the other archive");

        match self.then.recount(posts).await {
            Ok(posts) => Ok(posts),
            Err(then) => Err(RedditError::new(&format!("{first}, then {then}"))),
        }
    }

    async fn replies(&self, post: &Post) -> Result<Vec<Reply>, RedditError> {
        let first = match self.first.replies(post).await {
            Ok(replies) => return Ok(replies),
            Err(error) => error,
        };
        info!(%first, "reading the other archive");

        match self.then.replies(post).await {
            Ok(replies) => Ok(replies),
            Err(then) => Err(RedditError::new(&format!("{first}, then {then}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use reddit_domain::thread::{Message, RedditId};

    use super::*;

    struct Down(&'static str);

    struct Up;

    #[async_trait]
    impl Reddit for Down {
        async fn search(&self, _: &Query) -> Result<Vec<Post>, RedditError> {
            Err(RedditError::new(self.0))
        }

        async fn recount(&self, _: &[Post]) -> Result<Vec<Post>, RedditError> {
            Err(RedditError::new(self.0))
        }

        async fn replies(&self, _: &Post) -> Result<Vec<Reply>, RedditError> {
            Err(RedditError::new(self.0))
        }
    }

    #[async_trait]
    impl Reddit for Up {
        async fn search(&self, _: &Query) -> Result<Vec<Post>, RedditError> {
            let said = Message::new(
                "john_doe",
                "How is it?",
                1,
                datetime!(2024-08-27 10:00 UTC),
                "https://www.reddit.com/r/a/",
            );

            Ok(vec![Post::new(
                RedditId::new("1abc").unwrap(),
                "strollers",
                "Big stroller?",
                false,
                3,
                said,
            )])
        }

        async fn recount(&self, posts: &[Post]) -> Result<Vec<Post>, RedditError> {
            Ok(posts.to_vec())
        }

        async fn replies(&self, _: &Post) -> Result<Vec<Reply>, RedditError> {
            Ok(vec![])
        }
    }

    #[tokio::test]
    async fn the_other_archive_is_asked_when_the_first_fails_and_both_refusals_are_told_when_it_fails_too()
     {
        let query = Query::new("big stroller");
        let first_down = Down("Arctic Shift answered 422: Timeout. Maybe slow down a bit");
        let then_down = Down("PullPush answered 503");

        let rescued = Fallback::new(&first_down, &Up).search(&query).await;
        let first_up = Fallback::new(&Up, &then_down).search(&query).await;
        let failed = Fallback::new(&first_down, &then_down).search(&query).await;

        assert_eq!(rescued.map(|posts| posts.len()), Ok(1));
        assert_eq!(first_up.map(|posts| posts.len()), Ok(1));
        assert_eq!(
            failed.map(|posts| posts.len()),
            Err(RedditError::new(
                "Arctic Shift answered 422: Timeout. Maybe slow down a bit, then PullPush answered 503"
            ))
        );
    }
}
