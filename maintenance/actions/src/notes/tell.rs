use maintenance_domain::ids::ClientId;

use crate::chat::{ChatError, OperatorChat};

// a line from a client to the operator, headed by the client's name so they know who speaks
pub struct Tell<'a> {
    chat: &'a dyn OperatorChat,
}

impl<'a> Tell<'a> {
    pub fn new(chat: &'a dyn OperatorChat) -> Self {
        Self { chat }
    }

    pub async fn run(&self, client: &ClientId, text: &str) -> Result<(), ChatError> {
        let told = format!("{client}: {text}");

        self.chat.tell(&told).await
    }
}
