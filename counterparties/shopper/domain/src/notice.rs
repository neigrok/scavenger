use time::OffsetDateTime;

use crate::session::{SessionId, TurnId};
use crate::task::TaskId;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    Words,
    TaskReport,
}

impl NoticeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            NoticeKind::Words => "words",
            NoticeKind::TaskReport => "task_report",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "words" => Some(NoticeKind::Words),
            "task_report" => Some(NoticeKind::TaskReport),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewNotice {
    session: SessionId,
    text: String,
    kind: NoticeKind,
    task: Option<TaskId>,
    wakes: bool,
    kept_at: OffsetDateTime,
}

impl NewNotice {
    pub fn new(session: SessionId, text: &str, wakes: bool, kept_at: OffsetDateTime) -> Self {
        Self {
            session,
            text: text.to_owned(),
            kind: NoticeKind::Words,
            task: None,
            wakes,
            kept_at,
        }
    }

    pub fn task_report(
        session: SessionId,
        task: TaskId,
        text: &str,
        kept_at: OffsetDateTime,
    ) -> Self {
        Self {
            session,
            text: text.to_owned(),
            kind: NoticeKind::TaskReport,
            task: Some(task),
            wakes: true,
            kept_at,
        }
    }

    pub fn with_kind(self, kind: NoticeKind) -> Self {
        Self { kind, ..self }
    }

    pub fn kind(&self) -> NoticeKind {
        self.kind
    }

    pub fn task(&self) -> Option<TaskId> {
        self.task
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
    kind: NoticeKind,
    task: Option<TaskId>,
    wakes: bool,
    turn: Option<TurnId>,
    kept_at: OffsetDateTime,
}

impl Notice {
    #[allow(clippy::too_many_arguments)]
    pub fn restored(
        id: NoticeId,
        session: SessionId,
        text: &str,
        kind: NoticeKind,
        task: Option<TaskId>,
        wakes: bool,
        turn: Option<TurnId>,
        kept_at: OffsetDateTime,
    ) -> Self {
        Self {
            id,
            session,
            text: text.to_owned(),
            kind,
            task,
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

    pub fn kind(&self) -> NoticeKind {
        self.kind
    }

    pub fn task(&self) -> Option<TaskId> {
        self.task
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
