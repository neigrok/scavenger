use counterparty_domain::report::{Claim, Grounds};

use crate::video::{Moment, Video};

// a claim as the model proposes it: the video by its number among those watched, from 1, and the moment it is said at as
// the transcript shows it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heard {
    video: usize,
    at: String,
    says: String,
    who: String,
}

impl Heard {
    pub fn new(video: usize, at: &str, says: &str, who: &str) -> Self {
        Self {
            video,
            at: at.to_owned(),
            says: says.to_owned(),
            who: who.to_owned(),
        }
    }
}

// the videos watched for an inquiry, numbered from 1 in the order the model reads them, which a claim has to stand on
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Watched {
    videos: Vec<Video>,
}

impl Watched {
    pub fn new(videos: Vec<Video>) -> Self {
        Self { videos }
    }

    pub fn videos(&self) -> &[Video] {
        &self.videos
    }

    pub fn is_empty(&self) -> bool {
        self.videos.is_empty()
    }
}

impl Grounds for Watched {
    type Proposed = Heard;

    // a claim stands on a video watched, at a moment inside it, and plays from there; when it was said is when the video
    // was put up, which the model isn't asked
    fn claim(&self, heard: &Heard) -> Option<Claim> {
        let video = self.videos.get(heard.video.checked_sub(1)?)?;
        let at = Moment::parse(&heard.at)?;
        let length = video.found().length();
        if length.is_some_and(|length| at > length) {
            return None;
        }

        Some(Claim::new(
            &heard.says,
            &heard.who,
            video.month().as_deref(),
            &video.found().id().url_at(at),
        ))
    }
}

#[cfg(test)]
mod tests {
    use time::macros::date;

    use super::*;
    use crate::transcript::{Caption, Transcript};
    use crate::video::{Found, VideoId};

    #[test]
    fn a_claim_stands_on_a_video_watched_at_a_moment_inside_it_and_plays_from_there() {
        let id = VideoId::new("AAAAAAAAAA1").unwrap();
        let found = Found::new(
            id,
            "Big stroller review",
            "John Doe",
            Some(Moment::new(600)),
            None,
        );
        let transcript = Transcript::new(&[Caption::new(Moment::new(0), "the wheel squeaks")]);
        let watched = Watched::new(vec![Video::new(
            found,
            Some(date!(2024 - 08 - 27)),
            transcript,
        )]);
        let heard = |video: usize, at: &str| {
            let claim = watched.claim(&Heard::new(video, at, "The wheel squeaks.", "an owner"));
            claim.map(|claim| (claim.url().to_owned(), claim.when().map(str::to_owned)))
        };

        let claims = [
            heard(1, "4:12"),
            heard(1, "10:01"),
            heard(1, "soon"),
            heard(2, "0:10"),
            heard(0, "0:10"),
        ];

        assert_eq!(
            claims,
            [
                Some((
                    "https://www.youtube.com/watch?v=AAAAAAAAAA1&t=252s".to_owned(),
                    Some("Aug 2024".to_owned())
                )),
                None,
                None,
                None,
                None,
            ]
        );
    }
}
