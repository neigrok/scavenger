// who made a caption track: people who wrote it, or YouTube's speech recognition
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    Written,
    Recognized,
}

// a caption track of a video, by its language as YouTube names it ("en", "en-GB", "en-orig"), and where it is fetched
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    language: String,
    made: Made,
    url: String,
}

impl Track {
    pub fn new(language: &str, made: Made, url: &str) -> Self {
        Self {
            language: language.to_owned(),
            made,
            url: url.to_owned(),
        }
    }

    pub fn language(&self) -> &str {
        &self.language
    }

    pub fn url(&self) -> &str {
        &self.url
    }
}

// the caption tracks a video has, and the language it is spoken in where YouTube knows it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tracks {
    spoken: Option<String>,
    tracks: Vec<Track>,
}

impl Tracks {
    // YouTube's recognition of the speech as it is spoken; its other recognized tracks are machine translations of it
    const ORIGINAL: &str = "-orig";

    pub fn new(spoken: Option<&str>, tracks: Vec<Track>) -> Self {
        Self {
            spoken: spoken.map(str::to_lowercase),
            tracks,
        }
    }

    // the track that says what is said as it is said: one people wrote in the spoken language, else the speech as YouTube
    // recognized it, else the one track people wrote when YouTube doesn't know the language. Never a translation
    pub fn readable(&self) -> Option<&Track> {
        // "en" of "en-US", of "en-GB" and of "en-orig"
        let spoken = self.spoken.as_deref().and_then(|spoken| spoken.split(['-', '_']).next());
        let written = self.tracks.iter().filter(|track| track.made == Made::Written);
        let written = written.filter(|track| track.language != "live_chat").collect::<Vec<_>>();

        let written_as_spoken = written.iter().find(|track| {
            let language = track.language.split(['-', '_']).next().map(str::to_lowercase);
            language.as_deref() == spoken
        });
        if let Some(track) = written_as_spoken {
            return Some(track);
        }

        let recognized = self.tracks.iter().find(|track| {
            track.made == Made::Recognized && track.language.ends_with(Self::ORIGINAL)
        });
        if let Some(track) = recognized {
            return Some(track);
        }

        match (spoken, &written[..]) {
            (None, [only]) => Some(only),
            (None | Some(_), _) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_track_read_is_written_in_the_spoken_language_or_recognized_from_the_speech_and_never_translated()
     {
        let track = |language: &str, made| Track::new(language, made, language);
        let read = |spoken: Option<&str>, tracks: Vec<Track>| {
            let tracks = Tracks::new(spoken, tracks);
            tracks.readable().map(|track| track.language().to_owned())
        };

        let reads = [
            read(
                Some("en-US"),
                vec![
                    track("de", Made::Written),
                    track("en-GB", Made::Written),
                    track("en-orig", Made::Recognized),
                ],
            ),
            read(
                Some("ru"),
                vec![
                    track("en", Made::Written),
                    track("en", Made::Recognized),
                    track("ru-orig", Made::Recognized),
                ],
            ),
            read(
                None,
                vec![
                    track("live_chat", Made::Written),
                    track("ar", Made::Written),
                ],
            ),
            read(
                Some("ru"),
                vec![track("en", Made::Written), track("ru", Made::Recognized)],
            ),
            read(
                None,
                vec![track("en", Made::Written), track("de", Made::Written)],
            ),
        ];

        assert_eq!(
            reads,
            [
                Some("en-GB".to_owned()),
                Some("ru-orig".to_owned()),
                Some("ar".to_owned()),
                None,
                None,
            ]
        );
    }
}
