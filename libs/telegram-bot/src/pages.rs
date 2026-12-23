use crate::messages::{Button, Upload};

// a message laid out in blocks, with its photos and buttons among its text; Telegram holds up to 500 blocks, 50 photos
// and 32,768 characters of it
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    blocks: Vec<Block>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Heading(String),
    Paragraph(Vec<Span>),
    // small print, set apart from the text above it
    Footer(String),
    Checklist(Checklist),
    // a point a line
    List(Vec<Vec<Span>>),
    Photo(Upload),
    // one row of up to eight
    Buttons(Vec<Button>),
    // shown as its summary, and whole once the reader opens it
    Fold { summary: String, blocks: Vec<Block> },
    Divider,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Span {
    Plain(String),
    Bold(String),
    Italic(String),
    Link { text: String, url: String },
}

// one line or more: Telegram refuses a message with an empty list
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checklist {
    tasks: Vec<Task>,
}

// a line of a checklist, which the bot ticks and its reader can't
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    text: String,
    is_done: bool,
}

impl Page {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_block(self, block: Block) -> Self {
        let mut blocks = self.blocks;
        blocks.push(block);

        Self { blocks }
    }

    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }
}

impl Block {
    pub fn plain(text: &str) -> Self {
        Self::Paragraph(vec![Span::Plain(text.to_owned())])
    }
}

impl Checklist {
    pub fn new(tasks: Vec<Task>) -> Option<Self> {
        if tasks.is_empty() {
            return None;
        }

        Some(Self { tasks })
    }

    pub fn tasks(&self) -> &[Task] {
        &self.tasks
    }
}

impl Task {
    pub fn new(text: &str, is_done: bool) -> Self {
        Self {
            text: text.to_owned(),
            is_done,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_done(&self) -> bool {
        self.is_done
    }
}
