use std::fmt;

use thiserror::Error;
use uuid::{Uuid, uuid};

const QUESTIONS: Uuid = uuid!("bb765013-0f98-41aa-b6c8-55d030ae85d8");
const COMMANDS: Uuid = uuid!("03e1b768-0b57-4f92-a582-0358e32e34c6");

// a service the operator talks with, by its name in the clients file
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClientId(String);

impl ClientId {
    pub fn new(id: &str) -> Self {
        Self(id.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ClientId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

// the asker's own name for a question: asked again by it, it is the same question
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct QuestionKey(String);

#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error("a question's key is 1 to 100 letters, digits, '.', '_' or '-', and {0:?} isn't")]
pub struct MalformedKey(String);

impl QuestionKey {
    pub fn new(key: &str) -> Result<Self, MalformedKey> {
        let allowed =
            |character: char| character.is_ascii_alphanumeric() || "._-".contains(character);
        if !(1..=100).contains(&key.len()) || !key.chars().all(allowed) {
            return Err(MalformedKey(key.to_owned()));
        }

        Ok(Self(key.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for QuestionKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

// made of its asker and key, so a question asked again is known by the same id
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct QuestionId(Uuid);

impl QuestionId {
    pub fn new(asker: &ClientId, key: &QuestionKey) -> Self {
        let name = format!("{asker}/{key}");

        Self(Uuid::new_v5(&QUESTIONS, name.as_bytes()))
    }

    pub fn from_uuid(uuid: Uuid) -> Self {
        Self(uuid)
    }

    pub fn uuid(self) -> Uuid {
        self.0
    }
}

// what was said to a client, made of what caused it, so it is said once however often that is read
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SaidId(Uuid);

impl SaidId {
    // the answer to a question: one per question
    pub fn answering(question: QuestionId) -> Self {
        Self(Uuid::new_v5(&question.uuid(), b"answer"))
    }

    // a command: one per message the operator wrote it in
    pub fn commanded(message: ChatMessage) -> Self {
        let name = format!("command/{}", message.value());

        Self(Uuid::new_v5(&COMMANDS, name.as_bytes()))
    }

    pub fn from_uuid(uuid: Uuid) -> Self {
        Self(uuid)
    }

    pub fn uuid(self) -> Uuid {
        self.0
    }
}

// a command's name, as the operator writes it after the slash: what Telegram allows, 1 to 32 of a-z, 0-9 and _
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CommandName(String);

#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error("a command's name is 1 to 32 of a-z, 0-9 and _, and {0:?} isn't")]
pub struct MalformedCommand(String);

impl CommandName {
    pub fn new(name: &str) -> Result<Self, MalformedCommand> {
        let allowed = |character: char| matches!(character, 'a'..='z' | '0'..='9' | '_');
        if !(1..=32).contains(&name.len()) || !name.chars().all(allowed) {
            return Err(MalformedCommand(name.to_owned()));
        }

        Ok(Self(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for CommandName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

// a message in the operator's chat with the bot, by its number there
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChatMessage(i64);

impl ChatMessage {
    pub fn new(number: i64) -> Self {
        Self(number)
    }

    pub fn value(self) -> i64 {
        self.0
    }
}

// the chat's own id of a press, to answer it by
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PressToken(String);

impl PressToken {
    pub fn new(token: &str) -> Self {
        Self(token.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_is_known_by_its_asker_and_key_alone() {
        let shopper = ClientId::new("shopper");
        let telegram = ClientId::new("telegram");
        let access = QuestionKey::new("access-100").unwrap();
        let code = QuestionKey::new("code-1").unwrap();

        assert_eq!(
            QuestionId::new(&shopper, &access),
            QuestionId::new(&shopper, &access)
        );
        assert_ne!(
            QuestionId::new(&shopper, &access),
            QuestionId::new(&telegram, &access)
        );
        assert_ne!(
            QuestionId::new(&shopper, &access),
            QuestionId::new(&shopper, &code)
        );
    }

    #[test]
    fn keys_and_command_names_are_what_a_path_and_telegram_take() {
        let keys =
            ["access-100", "", "a/b", &"k".repeat(101)].map(|key| QuestionKey::new(key).is_ok());
        let names = ["status", "sign_out", "Status", "", &"s".repeat(33)]
            .map(|name| CommandName::new(name).is_ok());

        assert_eq!(keys, [true, false, false, false]);
        assert_eq!(names, [true, true, false, false, false]);
    }
}
