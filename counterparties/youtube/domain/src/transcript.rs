use crate::video::Moment;

// a piece of text a caption track shows, from a moment of the video on
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caption {
    at: Moment,
    text: String,
}

impl Caption {
    pub fn new(at: Moment, text: &str) -> Self {
        Self {
            at,
            text: text.to_owned(),
        }
    }
}

// a stretch of what is said, from the moment it begins
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    at: Moment,
    text: String,
}

impl Line {
    pub fn at(&self) -> Moment {
        self.at
    }

    pub fn text(&self) -> &str {
        &self.text
    }
}

// what is said in a video, a line for each stretch of it, so that a claim can point at the moment it is said at
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transcript {
    lines: Vec<Line>,
}

impl Transcript {
    // a line spans this many seconds at most: short enough to point at, long enough to read on
    const STRETCH: u32 = 30;
    // about forty minutes of talk: the rest of a longer video isn't read
    const MOST_WORDS: usize = 6000;

    pub fn new(captions: &[Caption]) -> Self {
        let mut lines = Vec::<Line>::new();
        let mut words = 0;

        for caption in captions {
            let said = caption.text.split_whitespace().collect::<Vec<_>>();
            if said.is_empty() {
                continue;
            }

            words += said.len();
            if words > Self::MOST_WORDS {
                break;
            }

            let said = said.join(" ");
            match lines.last_mut() {
                Some(line) if caption.at.seconds() < line.at.seconds() + Self::STRETCH => {
                    line.text = format!("{} {said}", line.text);
                }
                Some(_) | None => lines.push(Line {
                    at: caption.at,
                    text: said,
                }),
            }
        }

        Self { lines }
    }

    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captions_are_read_in_stretches_of_half_a_minute_from_the_moment_each_begins() {
        let captions = [
            Caption::new(Moment::new(3), "today we look at\n"),
            Caption::new(Moment::new(5), "\n"),
            Caption::new(Moment::new(20), "  the big   stroller"),
            Caption::new(Moment::new(33), "it folds"),
            Caption::new(Moment::new(70), "with one hand"),
        ];

        let transcript = Transcript::new(&captions);
        let lines = transcript.lines().iter().map(|line| (line.at().clock(), line.text()));

        assert_eq!(
            lines.collect::<Vec<_>>(),
            [
                ("0:03".to_owned(), "today we look at the big stroller"),
                ("0:33".to_owned(), "it folds"),
                ("1:10".to_owned(), "with one hand"),
            ]
        );
    }
}
