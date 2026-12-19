use time::Date;
use time::macros::format_description;

use crate::transcript::Transcript;

// a video's id on YouTube: eleven letters, digits, - and _
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VideoId(String);

impl VideoId {
    pub fn new(id: &str) -> Option<Self> {
        let is_id = id.len() == 11
            && id.chars().all(|char| char.is_ascii_alphanumeric() || char == '-' || char == '_');

        is_id.then(|| Self(id.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn url(&self) -> String {
        format!("https://www.youtube.com/watch?v={}", self.0)
    }

    // the address that plays the video from this moment
    pub fn url_at(&self, moment: Moment) -> String {
        format!("{}&t={}s", self.url(), moment.seconds())
    }
}

// a point in a video, by the seconds from its start
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Moment(u32);

impl Moment {
    pub const fn new(seconds: u32) -> Self {
        Self(seconds)
    }

    // as a clock shows it: "4:12", "1:02:03", or plain seconds; brackets around it are left out
    pub fn parse(clock: &str) -> Option<Self> {
        let clock = clock.trim().trim_start_matches('[').trim_end_matches(']');
        let parts = clock.split(':').map(str::parse::<u32>).collect::<Result<Vec<_>, _>>().ok()?;

        let seconds = match parts[..] {
            [seconds] => seconds,
            [minutes, seconds] if seconds < 60 => minutes * 60 + seconds,
            [hours, minutes, seconds] if minutes < 60 && seconds < 60 => {
                hours * 3600 + minutes * 60 + seconds
            }
            _ => return None,
        };

        Some(Self(seconds))
    }

    pub fn seconds(self) -> u32 {
        self.0
    }

    pub fn clock(self) -> String {
        let hours = self.0 / 3600;
        let minutes = self.0 % 3600 / 60;
        let seconds = self.0 % 60;

        match hours {
            0 => format!("{minutes}:{seconds:02}"),
            _ => format!("{hours}:{minutes:02}:{seconds:02}"),
        }
    }
}

// a video as a search shows it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    id: VideoId,
    title: String,
    channel: String,
    // none for a stream, live or to come
    length: Option<Moment>,
    views: Option<u64>,
}

impl Found {
    pub fn new(
        id: VideoId,
        title: &str,
        channel: &str,
        length: Option<Moment>,
        views: Option<u64>,
    ) -> Self {
        Self {
            id,
            title: title.trim().to_owned(),
            channel: channel.trim().to_owned(),
            length,
            views,
        }
    }

    pub fn id(&self) -> &VideoId {
        &self.id
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn channel(&self) -> &str {
        &self.channel
    }

    pub fn length(&self) -> Option<Moment> {
        self.length
    }

    pub fn views(&self) -> Option<u64> {
        self.views
    }
}

// a video watched: what a search showed of it, when it was put up, and what is said in it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Video {
    found: Found,
    uploaded: Option<Date>,
    transcript: Transcript,
}

impl Video {
    pub fn new(found: Found, uploaded: Option<Date>, transcript: Transcript) -> Self {
        Self {
            found,
            uploaded,
            transcript,
        }
    }

    pub fn found(&self) -> &Found {
        &self.found
    }

    pub fn transcript(&self) -> &Transcript {
        &self.transcript
    }

    // the month it was put up, as a report says when: "Aug 2024"
    pub fn month(&self) -> Option<String> {
        let month = format_description!("[month repr:short] [year]");

        self.uploaded?.format(&month).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moment_reads_as_a_clock_shows_it_and_is_where_its_address_plays_from() {
        let read = ["4:12", "[1:02:03]", " 75 ", "4:75", "1:2:3:4", "four", ""].map(Moment::parse);
        let id = VideoId::new("AAAAAAAAAA1").unwrap();

        assert_eq!(
            read,
            [
                Some(Moment::new(252)),
                Some(Moment::new(3723)),
                Some(Moment::new(75)),
                None,
                None,
                None,
                None,
            ]
        );
        assert_eq!(
            [Moment::new(252).clock(), Moment::new(3723).clock()],
            ["4:12", "1:02:03"]
        );
        assert_eq!(
            id.url_at(Moment::new(252)),
            "https://www.youtube.com/watch?v=AAAAAAAAAA1&t=252s"
        );
        assert_eq!(
            ["AAAAAAAAAA1", "AAAA", "AAAAAAAAA/1"].map(|id| VideoId::new(id).is_some()),
            [true, false, false]
        );
    }
}
