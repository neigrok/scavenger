use time::OffsetDateTime;

use crate::session::{SessionId, TurnId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoticeId(i64);

impl NoticeId {
    pub fn new(id: i64) -> Self {
        Self(id)
    }

    pub fn value(self) -> i64 {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewNotice {
    session: SessionId,
    text: String,
    wakes: bool,
    kept_at: OffsetDateTime,
}

impl NewNotice {
    pub fn new(session: SessionId, text: &str, wakes: bool, kept_at: OffsetDateTime) -> Self {
        Self {
            session,
            text: text.to_owned(),
            wakes,
            kept_at,
        }
    }

    pub fn session(&self) -> SessionId {
        self.session
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn wakes(&self) -> bool {
        self.wakes
    }

    pub fn kept_at(&self) -> OffsetDateTime {
        self.kept_at
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    id: NoticeId,
    session: SessionId,
    text: String,
    wakes: bool,
    turn: Option<TurnId>,
    kept_at: OffsetDateTime,
}

impl Notice {
    pub fn restored(
        id: NoticeId,
        session: SessionId,
        text: &str,
        wakes: bool,
        turn: Option<TurnId>,
        kept_at: OffsetDateTime,
    ) -> Self {
        Self {
            id,
            session,
            text: text.to_owned(),
            wakes,
            turn,
            kept_at,
        }
    }

    pub fn id(&self) -> NoticeId {
        self.id
    }

    pub fn session(&self) -> SessionId {
        self.session
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn wakes(&self) -> bool {
        self.wakes
    }

    pub fn turn(&self) -> Option<TurnId> {
        self.turn
    }

    pub fn kept_at(&self) -> OffsetDateTime {
        self.kept_at
    }

    pub fn taken(self, turn: TurnId) -> Self {
        Self {
            turn: Some(turn),
            ..self
        }
    }
}
