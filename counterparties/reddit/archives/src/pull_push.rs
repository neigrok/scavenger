use std::time::Duration;

use async_trait::async_trait;
use reddit_actions::reddit::{Reddit, RedditError};
use reddit_domain::search::Query;
use reddit_domain::thread::{Post, Reply};

use crate::archive::Archive;
use crate::wire::{CommentIn, DataIn, PostIn};

// PullPush, api.pullpush.io, which carries on Pushshift's archive: it searches words across all of Reddit, newest
// first, in fifteen to thirty seconds, and keeps a post's score and replies counted as they were when it was archived.
// Its comments are a flat list, each naming what it answers
pub struct PullPush {
    archive: Archive,
}

impl PullPush {
    const RESULTS: &str = "100";
    const COMMENTS: &str = "100";

    // at its address, as https://api.pullpush.io
    pub fn new(address: &str) -> Self {
        Self {
            archive: Archive::new(
                "PullPush",
                address,
                Duration::from_secs(45),
                2,
                Duration::from_millis(500),
            ),
        }
    }
}

#[async_trait]
impl Reddit for PullPush {
    async fn search(&self, query: &Query) -> Result<Vec<Post>, RedditError> {
        let mut asked = vec![("q", query.words()), ("size", Self::RESULTS)];
        asked.extend(query.subreddit().map(|subreddit| ("subreddit", subreddit)));

        let body = self.archive.get("/reddit/search/submission/", &asked).await?;

        let posts = serde_json::from_slice::<DataIn<Vec<PostIn>>>(&body)
            .map_err(|error| RedditError::new(&format!("PullPush's posts don't read: {error}")))?;

        Ok(posts.data().unwrap_or_default().iter().filter_map(PostIn::post).collect())
    }

    async fn recount(&self, _: &[Post]) -> Result<Vec<Post>, RedditError> {
        Err(RedditError::new(
            "PullPush keeps replies counted as they were when it archived the post",
        ))
    }

    async fn replies(&self, post: &Post) -> Result<Vec<Reply>, RedditError> {
        let id = post.id().as_str();
        let body = self
            .archive
            .get(
                "/reddit/search/comment/",
                &[("link_id", id), ("size", Self::COMMENTS)],
            )
            .await?;

        let comments =
            serde_json::from_slice::<DataIn<Vec<CommentIn>>>(&body).map_err(|error| {
                RedditError::new(&format!("PullPush's comments on {id} don't read: {error}"))
            })?;

        let comments = comments.data().unwrap_or_default();
        Ok(comments.iter().filter_map(|comment| comment.reply(post)).collect())
    }
}
