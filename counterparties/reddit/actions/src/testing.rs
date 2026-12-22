use async_trait::async_trait;
use counterparty_domain::report::{Inquiry, Proposed, Report};
use reddit_domain::read::{Quoted, ThreadsRead};
use reddit_domain::search::Query;
use reddit_domain::thread::{Message, Post, RedditId, Reply};
use time::macros::datetime;
use tokio::sync::Mutex;

use crate::reader::{ReadError, Reader};
use crate::reddit::{Reddit, RedditError};

// finds one post for whatever is searched, under which owners say the wheel squeaks; or turns every search away
#[derive(Default)]
pub struct FakeReddit {
    pub turns_away: bool,
    pub searched: Mutex<Vec<String>>,
}

impl FakeReddit {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn turning_away() -> Self {
        Self {
            turns_away: true,
            ..Self::default()
        }
    }

    pub fn url() -> &'static str {
        "https://www.reddit.com/r/strollers/comments/1abc/big_stroller/"
    }

    pub fn id(id: &str) -> RedditId {
        match RedditId::new(id) {
            Some(id) => id,
            None => unreachable!("the fake's ids are ids"),
        }
    }
}

#[async_trait]
impl Reddit for FakeReddit {
    async fn search(&self, query: &Query) -> Result<Vec<Post>, RedditError> {
        let searched = format!("{}: {}", query.subreddit(), query.words());
        self.searched.lock().await.push(searched);

        if self.turns_away {
            return Err(RedditError::new(
                "Arctic Shift answered 429, then PullPush answered 503",
            ));
        }

        let said = Message::new(
            "john_doe",
            "How is it after a year?",
            20,
            datetime!(2024-08-27 10:00 UTC),
            Self::url(),
        );

        Ok(vec![Post::new(
            Self::id("1abc"),
            "strollers",
            "Big stroller after a year?",
            false,
            0,
            said,
        )])
    }

    // the replies the post turns out to have
    async fn recount(&self, posts: &[Post]) -> Result<Vec<Post>, RedditError> {
        Ok(posts.iter().map(|post| post.clone().with_replies(3)).collect())
    }

    async fn replies(&self, post: &Post) -> Result<Vec<Reply>, RedditError> {
        let replies = ["The wheel squeaks.", "Ours too.", "Grease the axle."].iter().zip(1..).map(
            |(text, number)| {
                let url = format!("{}c{number}/", Self::url());
                let said = Message::new(
                    "jane_doe",
                    text,
                    10 - number,
                    datetime!(2024-08-27 10:00 UTC),
                    &url,
                );

                Reply::new(Self::id(&format!("c{number}")), post.id().clone(), said)
            },
        );

        Ok(replies.collect())
    }
}

// searches for recalls besides, and quotes the squeaking wheel of the first thread's first reply, as the answer to the
// first question
#[derive(Default)]
pub struct FakeReader {
    pub reported: Mutex<u32>,
}

impl FakeReader {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl Reader for FakeReader {
    async fn searches(&self, inquiry: &Inquiry) -> Result<Vec<Query>, ReadError> {
        let recalls = Query::new("strollers", &format!("{} recall", inquiry.about()));

        Ok(recalls.into_iter().collect())
    }

    async fn report(&self, inquiry: &Inquiry, read: &ThreadsRead) -> Result<Report, ReadError> {
        *self.reported.lock().await += 1;

        let squeaks = Quoted::new(
            1,
            2,
            "The wheel squeaks.",
            "an owner of a year, r/strollers",
        );
        let report = Report::new(
            inquiry,
            &[Proposed::new(1, "It squeaks.", vec![squeaks])],
            read,
        )?;

        Ok(report)
    }
}
