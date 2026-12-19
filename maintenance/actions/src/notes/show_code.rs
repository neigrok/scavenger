use maintenance_domain::ids::ClientId;

use crate::chat::{ChatError, OperatorChat};

// a link for the operator to scan, as a sign-in asks, under a caption headed by the client's name
pub struct ShowCode<'a> {
    chat: &'a dyn OperatorChat,
}

impl<'a> ShowCode<'a> {
    pub fn new(chat: &'a dyn OperatorChat) -> Self {
        Self { chat }
    }

    pub async fn run(&self, client: &ClientId, link: &str, caption: &str) -> Result<(), ChatError> {
        let captioned = format!("{client}: {caption}");

        self.chat.show_code(link, &captioned).await
    }
}
