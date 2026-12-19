use async_trait::async_trait;
use counterparty_domain::report::{Inquiry, Proposed, Report};
use time::macros::date;
use tokio::sync::Mutex;
use youtube_domain::transcript::{Caption, Transcript};
use youtube_domain::video::{Found, Moment, Video, VideoId};
use youtube_domain::watched::{Heard, Watched};

use crate::viewer::{ViewError, Viewer};
use crate::youtube::{YouTube, YouTubeError};

// shows one review for whatever is searched, in which the wheel squeaks; or turns every search away
#[derive(Default)]
pub struct FakeYouTube {
    pub turns_away: bool,
    pub searched: Mutex<Vec<String>>,
}

impl FakeYouTube {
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
impl YouTube for FakeYouTube {
    async fn search(&self, query: &str) -> Result<Vec<Found>, YouTubeError> {
        self.searched.lock().await.push(query.to_owned());

        if self.turns_away {
            return Err(YouTubeError::new("Sign in to confirm you're not a bot"));
        }

        let Some(id) = VideoId::new("AAAAAAAAAA1") else {
            unreachable!("the review's id is an id")
        };

        Ok(vec![Found::new(
            id,
            "Big stroller review",
            "John Doe",
            Some(Moment::new(600)),
            Some(1000),
        )])
    }

    async fn watch(&self, found: &Found) -> Result<Option<Video>, YouTubeError> {
        let said = Caption::new(Moment::new(252), "the wheel squeaks");
        let transcript = Transcript::new(&[said]);

        Ok(Some(Video::new(
            found.clone(),
            Some(date!(2024 - 08 - 27)),
            transcript,
        )))
    }
}

// searches for recalls besides, and hears the wheel squeak in the first video, as the answer to the first question
#[derive(Default)]
pub struct FakeViewer {
    pub reported: Mutex<u32>,
}

impl FakeViewer {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl Viewer for FakeViewer {
    async fn searches(&self, inquiry: &Inquiry) -> Result<Vec<String>, ViewError> {
        Ok(vec![format!("{} recall", inquiry.about())])
    }

    async fn report(&self, inquiry: &Inquiry, watched: &Watched) -> Result<Report, ViewError> {
        *self.reported.lock().await += 1;

        let squeaks = Heard::new(1, "4:12", "The wheel squeaks.", "an owner, John Doe");
        let report = Report::new(
            inquiry,
            &[Proposed::new(1, "It squeaks.", vec![squeaks])],
            watched,
        )?;

        Ok(report)
    }
}
