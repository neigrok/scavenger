use std::collections::BTreeMap;

use serde::Deserialize;
use time::Date;
use time::macros::format_description;
use youtube_domain::tracks::{Made, Track, Tracks};
use youtube_domain::transcript::Caption;
use youtube_domain::video::{Found, Moment, VideoId};

// what yt-dlp dumps of a search: the videos it shows, as flat as YouTube lists them
#[derive(Deserialize)]
pub struct SearchedIn {
    #[serde(default)]
    entries: Vec<EntryIn>,
}

#[derive(Deserialize)]
struct EntryIn {
    id: String,
    title: Option<String>,
    channel: Option<String>,
    uploader: Option<String>,
    // seconds, none for a stream
    duration: Option<f64>,
    view_count: Option<u64>,
}

impl SearchedIn {
    // one whose id isn't a video's, a channel or a playlist, is passed over
    pub fn found(&self) -> Vec<Found> {
        let found = self.entries.iter().filter_map(|entry| {
            let id = VideoId::new(&entry.id)?;
            let channel = entry.channel.as_deref().or(entry.uploader.as_deref());
            // a video's length is a few hours at most, in whole seconds as YouTube counts them
            let length = entry.duration.map(|seconds| Moment::new(seconds as u32));

            Some(Found::new(
                id,
                entry.title.as_deref().unwrap_or_default(),
                channel.unwrap_or_default(),
                length,
                entry.view_count,
            ))
        });

        found.collect()
    }
}

// what yt-dlp dumps of a video: when it was put up, the language it is spoken in, and its caption tracks by language
#[derive(Deserialize)]
pub struct VideoIn {
    upload_date: Option<String>,
    language: Option<String>,
    subtitles: Option<BTreeMap<String, Vec<FormatIn>>>,
    automatic_captions: Option<BTreeMap<String, Vec<FormatIn>>>,
}

// a track's captions in one format
#[derive(Deserialize)]
struct FormatIn {
    ext: String,
    url: Option<String>,
}

impl VideoIn {
    // json3 is the format that tells each piece's moment
    const FORMAT: &str = "json3";

    pub fn uploaded(&self) -> Option<Date> {
        let day = format_description!("[year][month][day]");

        Date::parse(self.upload_date.as_deref()?, &day).ok()
    }

    pub fn tracks(&self) -> Tracks {
        let made = [
            (Made::Written, &self.subtitles),
            (Made::Recognized, &self.automatic_captions),
        ];
        let tracks = made.into_iter().flat_map(|(made, tracks)| {
            tracks.iter().flatten().filter_map(move |(language, formats)| {
                let json3 = formats.iter().find(|format| format.ext == Self::FORMAT)?;

                Some(Track::new(language, made, json3.url.as_deref()?))
            })
        });

        Tracks::new(self.language.as_deref(), tracks.collect())
    }
}

// json3, YouTube's caption format: events, each shown from a moment on, in segments of text
#[derive(Deserialize)]
pub struct CaptionsIn {
    #[serde(default)]
    events: Vec<EventIn>,
}

#[derive(Deserialize)]
struct EventIn {
    #[serde(rename = "tStartMs", default)]
    start_ms: u64,
    #[serde(default)]
    segs: Vec<SegmentIn>,
}

#[derive(Deserialize)]
struct SegmentIn {
    #[serde(default)]
    utf8: String,
}

impl CaptionsIn {
    pub fn captions(&self) -> Vec<Caption> {
        let captions = self.events.iter().filter(|event| !event.segs.is_empty()).map(|event| {
            let text = event.segs.iter().map(|segment| segment.utf8.as_str()).collect::<String>();
            let at = u32::try_from(event.start_ms / 1000).unwrap_or(u32::MAX);

            Caption::new(Moment::new(at), &text)
        });

        captions.collect()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use time::macros::date;
    use youtube_domain::transcript::Transcript;

    use super::*;

    #[test]
    fn a_search_brings_the_videos_it_shows_and_passes_over_channels_and_playlists() {
        let dumped = json!({
            "entries": [
                {"id": "AAAAAAAAAA1", "title": "Big stroller review", "channel": "John Doe", "duration": 289.0, "view_count": 1000},
                {"id": "UCAAAAAAAAAAAAAAAAAAAAAA", "title": "A channel", "channel": null, "duration": null},
                {"id": "AAAAAAAAAA2", "title": "Live now", "channel": null, "uploader": "Jane Doe", "duration": null},
            ]
        });

        let searched = serde_json::from_value::<SearchedIn>(dumped).unwrap();

        assert_eq!(
            searched.found(),
            [
                Found::new(
                    VideoId::new("AAAAAAAAAA1").unwrap(),
                    "Big stroller review",
                    "John Doe",
                    Some(Moment::new(289)),
                    Some(1000)
                ),
                Found::new(
                    VideoId::new("AAAAAAAAAA2").unwrap(),
                    "Live now",
                    "Jane Doe",
                    None,
                    None
                ),
            ]
        );
    }

    #[test]
    fn a_video_has_its_tracks_in_json3_and_its_captions_in_pieces_from_their_moment() {
        let dumped = json!({
            "upload_date": "20240827",
            "language": "en-US",
            "subtitles": null,
            "automatic_captions": {
                "en-orig": [{"ext": "vtt", "url": "https://a.test/vtt"}, {"ext": "json3", "url": "https://a.test/orig"}],
                "de": [{"ext": "json3", "url": "https://a.test/de"}],
            },
            "formats": [{"format_id": "18"}],
        });
        let captions = json!({
            "events": [
                {"tStartMs": 0, "dDurationMs": 468319},
                {"tStartMs": 3840, "segs": [{"utf8": "today"}, {"utf8": " we look", "tOffsetMs": 280}]},
                {"tStartMs": 5349, "aAppend": 1, "segs": [{"utf8": "\n"}]},
                {"tStartMs": 61200, "segs": [{"utf8": "it folds"}]},
            ]
        });

        let video = serde_json::from_value::<VideoIn>(dumped).unwrap();
        let tracks = video.tracks();
        let captions = serde_json::from_value::<CaptionsIn>(captions).unwrap();
        let transcript = Transcript::new(&captions.captions());
        let lines = transcript.lines().iter().map(|line| (line.at().clock(), line.text()));

        assert_eq!(video.uploaded(), Some(date!(2024 - 08 - 27)));
        assert_eq!(
            tracks.readable().map(Track::url),
            Some("https://a.test/orig")
        );
        assert_eq!(
            lines.collect::<Vec<_>>(),
            [
                ("0:03".to_owned(), "today we look"),
                ("1:01".to_owned(), "it folds")
            ]
        );
    }
}
