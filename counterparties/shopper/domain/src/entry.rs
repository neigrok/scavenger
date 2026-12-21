use crate::session::SessionId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct EntryNumber(u32);

impl EntryNumber {
    pub fn new(number: u32) -> Self {
        Self(number)
    }

    pub fn value(self) -> u32 {
        self.0
    }

    pub fn next(self) -> Self {
        Self(self.0 + 1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryRole {
    User,
    Model,
    System,
}

impl EntryRole {
    pub fn as_str(self) -> &'static str {
        match self {
            EntryRole::User => "user",
            EntryRole::Model => "assistant",
            EntryRole::System => "system",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "user" => Some(EntryRole::User),
            "assistant" => Some(EntryRole::Model),
            "system" => Some(EntryRole::System),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearAt {
    NextUserMessage,
}

impl ClearAt {
    pub fn as_str(self) -> &'static str {
        match self {
            ClearAt::NextUserMessage => "next_user_message",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "next_user_message" => Some(ClearAt::NextUserMessage),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    session: SessionId,
    chapter: u32,
    number: EntryNumber,
    role: EntryRole,
    blocks: String,
    clear_at: Option<ClearAt>,
}

impl Entry {
    pub fn new(
        session: SessionId,
        chapter: u32,
        number: EntryNumber,
        role: EntryRole,
        blocks: &str,
    ) -> Self {
        Self {
            session,
            chapter,
            number,
            role,
            blocks: blocks.to_owned(),
            clear_at: None,
        }
    }

    pub fn with_clear_at(self, clear_at: Option<ClearAt>) -> Self {
        Self { clear_at, ..self }
    }

    pub fn restored(
        session: SessionId,
        chapter: u32,
        number: EntryNumber,
        role: EntryRole,
        blocks: String,
        clear_at: Option<ClearAt>,
    ) -> Self {
        Self {
            session,
            chapter,
            number,
            role,
            blocks,
            clear_at,
        }
    }

    pub fn session(&self) -> SessionId {
        self.session
    }

    pub fn chapter(&self) -> u32 {
        self.chapter
    }

    pub fn number(&self) -> EntryNumber {
        self.number
    }

    pub fn role(&self) -> EntryRole {
        self.role
    }

    pub fn blocks(&self) -> &str {
        &self.blocks
    }

    pub fn clear_at(&self) -> Option<ClearAt> {
        self.clear_at
    }
}
