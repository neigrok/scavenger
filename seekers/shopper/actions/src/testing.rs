use std::collections::BTreeMap;
use std::sync::Mutex;

use async_trait::async_trait;
use shopper_domain::message::{Message, MessageNumber, MessageState};
use shopper_domain::people::TelegramId;

use crate::chat::{Chat, ChatError, GroupId};
use crate::repositories::{MessageRepository, StoreError};

// keeps a message once by its chat and number, as the store's key does
pub struct FakeMessages {
    kept: Mutex<BTreeMap<(TelegramId, MessageNumber), Message>>,
}

impl FakeMessages {
    pub fn new() -> Self {
        Self {
            kept: Mutex::new(BTreeMap::new()),
        }
    }
}

#[async_trait]
impl MessageRepository for FakeMessages {
    async fn add(&self, message: &Message) -> Result<(), StoreError> {
        let mut kept = self.kept.lock().unwrap();
        kept.entry((message.person(), message.number())).or_insert_with(|| message.clone());

        Ok(())
    }

    async fn waiting(&self, person: TelegramId) -> Result<Vec<Message>, StoreError> {
        let kept = self.kept.lock().unwrap();
        let waiting = kept
            .values()
            .filter(|message| {
                message.person() == person && message.state() == MessageState::Waiting
            })
            .cloned()
            .collect();

        Ok(waiting)
    }

    async fn put_all(&self, messages: &[Message]) -> Result<(), StoreError> {
        let mut kept = self.kept.lock().unwrap();
        for message in messages {
            kept.insert((message.person(), message.number()), message.clone());
        }

        Ok(())
    }
}

// what the bot was made to do, a line each
pub struct FakeChat {
    done: Mutex<Vec<String>>,
}

impl FakeChat {
    pub fn new() -> Self {
        Self {
            done: Mutex::new(Vec::new()),
        }
    }

    pub fn done(&self) -> Vec<String> {
        self.done.lock().unwrap().clone()
    }
}

#[async_trait]
impl Chat for FakeChat {
    async fn say(&self, to: TelegramId, text: &str) -> Result<(), ChatError> {
        self.done.lock().unwrap().push(format!("to {to}: {text}"));

        Ok(())
    }

    async fn leave(&self, group: GroupId) -> Result<(), ChatError> {
        self.done.lock().unwrap().push(format!("left {}", group.value()));

        Ok(())
    }
}
