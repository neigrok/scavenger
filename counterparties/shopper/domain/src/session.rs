use std::fmt;

use uuid::Uuid;

use crate::people::TelegramId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SessionId {
    Chat(TelegramId),
    Task(Uuid),
}

impl SessionId {
    pub fn chat(person: TelegramId) -> Self {
        Self::Chat(person)
    }

    pub fn task(task: Uuid) -> Self {
        Self::Task(task)
    }

    pub fn parse(text: &str) -> Option<Self> {
        if let Some(person) = text.strip_prefix("chat:") {
            let person = person.parse().ok()?;
            return Some(Self::chat(TelegramId::new(person)));
        }
        if let Some(task) = text.strip_prefix("task:") {
            let task = Uuid::parse_str(task).ok()?;
            return Some(Self::task(task));
        }

        None
    }
}

impl fmt::Display for SessionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SessionId::Chat(person) => write!(f, "chat:{person}"),
            SessionId::Task(task) => write!(f, "task:{task}"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TurnId(Uuid);

impl TurnId {
    pub fn new(turn: Uuid) -> Self {
        Self(turn)
    }

    pub fn uuid(self) -> Uuid {
        self.0
    }
}

impl fmt::Display for TurnId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionState {
    Idle,
    Working { turn: TurnId },
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SessionError {
    #[error("the session is already taking a turn")]
    AlreadyWorking,
    #[error("the session is not taking a turn")]
    NotWorking,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    id: SessionId,
    person: TelegramId,
    chapter: u32,
    edition: String,
    state: SessionState,
    version: u32,
}

impl Session {
    pub fn new_chat(person: TelegramId, edition: &str) -> Self {
        Self {
            id: SessionId::chat(person),
            person,
            chapter: 1,
            edition: edition.to_owned(),
            state: SessionState::Idle,
            version: 1,
        }
    }

    pub fn new_task(id: SessionId, person: TelegramId, edition: &str) -> Self {
        Self {
            id,
            person,
            chapter: 1,
            edition: edition.to_owned(),
            state: SessionState::Idle,
            version: 1,
        }
    }

    pub fn restored(
        id: SessionId,
        person: TelegramId,
        chapter: u32,
        edition: &str,
        state: SessionState,
        version: u32,
    ) -> Self {
        Self {
            id,
            person,
            chapter,
            edition: edition.to_owned(),
            state,
            version,
        }
    }

    pub fn id(&self) -> SessionId {
        self.id
    }

    pub fn person(&self) -> TelegramId {
        self.person
    }

    pub fn chapter(&self) -> u32 {
        self.chapter
    }

    pub fn edition(&self) -> &str {
        &self.edition
    }

    pub fn state(&self) -> SessionState {
        self.state
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn claim(mut self, turn: TurnId) -> Result<Self, SessionError> {
        if self.state != SessionState::Idle {
            return Err(SessionError::AlreadyWorking);
        }

        self.state = SessionState::Working { turn };
        self.version += 1;

        Ok(self)
    }

    // a new chapter keeps the same turn and version change until the claim it belongs to is kept
    pub fn with_next_chapter(self, edition: &str) -> Self {
        Self {
            chapter: self.chapter + 1,
            edition: edition.to_owned(),
            ..self
        }
    }

    pub fn finish(mut self) -> Result<Self, SessionError> {
        if matches!(self.state, SessionState::Idle) {
            return Err(SessionError::NotWorking);
        }

        self.state = SessionState::Idle;
        self.version += 1;

        Ok(self)
    }

    pub fn next_version(self) -> Self {
        Self {
            version: self.version + 1,
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_session_is_claimed_once_and_released_to_idle_at_the_next_version() {
        let john = TelegramId::new(100);
        let session = Session::new_chat(john, "edition");
        let turn = TurnId::new(Uuid::from_u128(1));

        let claimed = session.clone().claim(turn).unwrap();
        let twice = claimed.clone().claim(turn);
        let released = claimed.clone().finish().unwrap();

        assert_eq!(claimed.id(), SessionId::chat(john));
        assert_eq!(
            (claimed.state(), claimed.version()),
            (SessionState::Working { turn }, 2)
        );
        assert_eq!(twice, Err(SessionError::AlreadyWorking));
        assert_eq!(
            (released.state(), released.version()),
            (SessionState::Idle, 3)
        );
        assert_eq!(
            session.claim(turn).unwrap().with_next_chapter("next").chapter(),
            2
        );
    }
}
