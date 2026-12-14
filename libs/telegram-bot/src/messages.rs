// Telegram counts a text's length in UTF-16 units: 4096 for a message, 1024 for a photo's caption
const LONGEST_TEXT: usize = 4096;
const LONGEST_CAPTION: usize = 1024;

// a message of text; it shows no link previews, since its buttons carry its links
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text {
    text: String,
    markup: Markup,
}

impl Text {
    pub fn new(text: &str) -> Self {
        Self {
            text: cut(text, LONGEST_TEXT),
            markup: Markup::None,
        }
    }

    pub fn with_buttons(self, buttons: Buttons) -> Self {
        Self {
            markup: Markup::Buttons(buttons),
            ..self
        }
    }

    // the person's app opens a reply to it, so their answer is told from their other messages
    pub fn forcing_reply(self) -> Self {
        Self {
            markup: Markup::ForceReply,
            ..self
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn markup(&self) -> &Markup {
        &self.markup
    }
}

// a photo the bot uploads, with a caption under it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Photo {
    file: Upload,
    caption: String,
    markup: Markup,
}

impl Photo {
    pub fn new(file: Upload, caption: &str) -> Self {
        Self {
            file,
            caption: cut(caption, LONGEST_CAPTION),
            markup: Markup::None,
        }
    }

    pub fn with_buttons(self, buttons: Buttons) -> Self {
        Self {
            markup: Markup::Buttons(buttons),
            ..self
        }
    }

    pub fn file(&self) -> &Upload {
        &self.file
    }

    pub fn caption(&self) -> &str {
        &self.caption
    }

    pub fn markup(&self) -> &Markup {
        &self.markup
    }
}

// a file's bytes, as the bot uploads them: Telegram can't fetch what sits behind another service's token
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upload {
    name: String,
    media_type: String,
    bytes: Vec<u8>,
}

impl Upload {
    pub fn new(name: &str, media_type: &str, bytes: Vec<u8>) -> Self {
        Self {
            name: name.to_owned(),
            media_type: media_type.to_owned(),
            bytes,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn media_type(&self) -> &str {
        &self.media_type
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

// what a message offers under it
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Markup {
    None,
    Buttons(Buttons),
    ForceReply,
}

// rows of buttons under a message; none at all takes a message's buttons away
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Buttons {
    rows: Vec<Vec<Button>>,
}

impl Buttons {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_row(self, row: Vec<Button>) -> Self {
        let mut rows = self.rows;
        rows.push(row);

        Self { rows }
    }

    pub fn rows(&self) -> &[Vec<Button>] {
        &self.rows
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    text: String,
    action: Action,
}

// what a button does: opens an address, or tells the bot it was pressed
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Open { url: String },
    // Telegram carries up to 64 bytes of data back with a press
    Press { data: String },
}

impl Button {
    pub fn open(text: &str, url: &str) -> Self {
        Self {
            text: text.to_owned(),
            action: Action::Open {
                url: url.to_owned(),
            },
        }
    }

    pub fn press(text: &str, data: &str) -> Self {
        Self {
            text: text.to_owned(),
            action: Action::Press {
                data: data.to_owned(),
            },
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn action(&self) -> &Action {
        &self.action
    }
}

// a text past Telegram's length ends in an ellipsis, so its reader sees it goes on
fn cut(text: &str, longest: usize) -> String {
    if text.encode_utf16().count() <= longest {
        return text.to_owned();
    }

    let mut length = 0;
    let kept = text
        .chars()
        .take_while(|character| {
            length += character.len_utf16();
            length < longest
        })
        .collect::<String>();

    format!("{kept}…")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_past_telegrams_length_is_cut_with_an_ellipsis_counted_as_telegram_counts() {
        let photo = Upload::new("photo-1.jpg", "image/jpeg", Vec::new());
        let fits = "👍".repeat(512);
        let past_by_its_last = format!("{}👍", "a".repeat(1023));
        let far_past = "👍".repeat(600);

        let captions = [&fits, &past_by_its_last, &far_past]
            .map(|caption| Photo::new(photo.clone(), caption).caption().to_owned());

        assert_eq!(
            captions,
            [
                fits.clone(),
                format!("{}…", "a".repeat(1023)),
                format!("{}…", "👍".repeat(511)),
            ]
        );
    }
}
