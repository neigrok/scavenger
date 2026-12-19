use async_trait::async_trait;
use counterparty_domain::report::{Inquiry, Proposed, Report};
use reddit_domain::read::{Quoted, ThreadsRead};
use reddit_domain::thread::{Found, Message, Thread, ThreadId};
use time::macros::datetime;
use tokio::sync::Mutex;

use crate::reader::{ReadError, Reader};
use crate::reddit::{Reddit, RedditError};

// shows one thread for whatever is searched, in which an owner's wheel squeaks; or turns every search away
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
}

#[async_trait]
impl Reddit for FakeReddit {
    async fn search(&self, query: &str) -> Result<Vec<Found>, RedditError> {
        self.searched.lock().await.push(query.to_owned());

        if self.turns_away {
            return Err(RedditError::new("too many requests, 429"));
        }

        let Some(id) = ThreadId::new("1abc") else {
            unreachable!("the thread's id is an id")
        };

        Ok(vec![Found::new(
            id,
            "strollers",
            "Big stroller after a year?",
            12,
            false,
        )])
    }

    async fn read(&self, found: &Found) -> Result<Thread, RedditError> {
        let posted = datetime!(2024-08-27 10:00 UTC);
        let url = "https://www.reddit.com/r/strollers/comments/1abc/big_stroller/";
        let opening = Message::new("john_doe", "How is it after a year?", 20, posted, url, 0);
        let reply = Message::new(
            "jane_doe",
            "The wheel squeaks.",
            10,
            posted,
            &format!("{url}c1/"),
            1,
        );

        Ok(Thread::new(found.clone(), opening, &[reply]))
    }
}

// searches for recalls besides, and quotes the squeaking wheel of the first thread's reply, as the answer to the first
// question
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
    async fn searches(&self, inquiry: &Inquiry) -> Result<Vec<String>, ReadError> {
        Ok(vec![format!("{} recall", inquiry.about())])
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
