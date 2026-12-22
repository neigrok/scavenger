use std::time::Duration;

use async_trait::async_trait;
use reddit_actions::reddit::{Reddit, RedditError};
use reddit_domain::search::Query;
use reddit_domain::thread::{Post, Reply};
use serde_json::Value;

use crate::archive::Archive;
use crate::wire::{CountIn, DataIn, PostIn, ThingIn};

// Arctic Shift, arctic-shift.photon-reddit.com: Reddit kept as it is posted, its scores and replies counted again
// within two days. It reads a thread's comments as a tree in a second or two and counts a hundred posts' replies at
// once, but searches words only within a subreddit, where a busy one may time out. It asks to be asked gently
pub struct ArcticShift {
    archive: Archive,
}

impl ArcticShift {
    const RESULTS: &str = "100";
    const COMMENTS: &str = "100";
    // the ids it takes in one request
    const COUNTED_AT_ONCE: usize = 500;

    // at its address, as https://arctic-shift.photon-reddit.com
    pub fn new(address: &str) -> Self {
        Self {
            archive: Archive::new(
                "Arctic Shift",
                address,
                Duration::from_secs(30),
                1,
                Duration::from_millis(500),
            ),
        }
    }
}

#[async_trait]
impl Reddit for ArcticShift {
    async fn search(&self, query: &Query) -> Result<Vec<Post>, RedditError> {
        let body = self
            .archive
            .get(
                "/api/posts/search",
                &[
                    ("subreddit", query.subreddit()),
                    ("query", query.words()),
                    ("limit", Self::RESULTS),
                ],
            )
            .await?;

        let posts = serde_json::from_slice::<DataIn<Vec<Value>>>(&body).map_err(|error| {
            RedditError::new(&format!("Arctic Shift's posts don't read: {error}"))
        })?;

        Ok(posts.items::<PostIn>().iter().filter_map(PostIn::post).collect())
    }

    async fn recount(&self, posts: &[Post]) -> Result<Vec<Post>, RedditError> {
        let mut recounted = Vec::new();

        for some in posts.chunks(Self::COUNTED_AT_ONCE) {
            let ids = some.iter().map(|post| post.id().as_str()).collect::<Vec<_>>().join(",");
            let body = self
                .archive
                .get(
                    "/api/posts/ids",
                    &[("ids", &ids), ("fields", "id,num_comments")],
                )
                .await?;

            let counts = serde_json::from_slice::<DataIn<Vec<Value>>>(&body).map_err(|error| {
                RedditError::new(&format!("Arctic Shift's counts don't read: {error}"))
            })?;
            let counts = counts.items::<CountIn>();
            recounted.extend(some.iter().filter_map(|post| CountIn::recounted(&counts, post)));
        }

        Ok(recounted)
    }

    async fn replies(&self, post: &Post) -> Result<Vec<Reply>, RedditError> {
        let link = format!("t3_{}", post.id().as_str());
        let body = self
            .archive
            .get(
                "/api/comments/tree",
                &[("link_id", &link), ("limit", Self::COMMENTS)],
            )
            .await?;

        let tree = serde_json::from_slice::<DataIn<Vec<Value>>>(&body).map_err(|error| {
            RedditError::new(&format!(
                "Arctic Shift's comments on {link} don't read: {error}"
            ))
        })?;

        Ok(ThingIn::replies(&tree.items::<ThingIn>(), post))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "reads Arctic Shift"]
    async fn the_live_archive_finds_posts_in_a_community_counts_them_again_and_reads_their_replies()
    {
        let archive = ArcticShift::new("https://arctic-shift.photon-reddit.com");
        let query = Query::new("COROLLA", "cvt").unwrap();

        let posts = archive.search(&query).await.unwrap();
        let recounted = archive.recount(&posts).await.unwrap();
        let busiest = recounted.iter().max_by_key(|post| post.replies()).unwrap();
        let replies = archive.replies(busiest).await.unwrap();

        assert!(posts.iter().all(|post| post.subreddit().eq_ignore_ascii_case("COROLLA")));
        assert!(!replies.is_empty());
    }
}
