use serde::Deserialize;
use serde_json::Value;

use crate::ids::{ChatId, MessageId, PressId, UpdateId, UserId};

// the bot asks for these kinds alone, so every other kind reads as `Event::Other`
pub(crate) const READ: [&str; 3] = ["message", "callback_query", "my_chat_member"];

// one thing that happened to the bot, which Telegram sends until the bot confirms it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    id: UpdateId,
    event: Event,
}

impl Update {
    pub fn id(&self) -> UpdateId {
        self.id
    }

    pub fn event(&self) -> &Event {
        &self.event
    }

    // an update that doesn't read is still taken by its id, so the ones after it get through
    pub(crate) fn read(sent: Value) -> Result<Self, serde_json::Error> {
        let numbered: NumberedIn = serde_json::from_value(sent.clone())?;

        match serde_json::from_value::<UpdateIn>(sent) {
            Ok(update) => Ok(Self::from(update)),
            Err(error) => Ok(Self {
                id: numbered.update_id,
                event: Event::Unreadable {
                    reason: error.to_string(),
                },
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Message(Message),
    Press(Press),
    // someone added the bot to a group or a channel it wasn't in
    Added(Chat),
    // what the bot doesn't read: a press from an inline message, the bot leaving a chat or blocked in one
    Other,
    // an update in a shape this library no longer reads
    Unreadable { reason: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    id: MessageId,
    chat: Chat,
    sender: Option<User>,
    text: Option<String>,
    replying_to: Option<MessageId>,
}

impl Message {
    pub fn id(&self) -> MessageId {
        self.id
    }

    pub fn chat(&self) -> &Chat {
        &self.chat
    }

    // none for a post a channel or a group writes as itself
    pub fn sender(&self) -> Option<&User> {
        self.sender.as_ref()
    }

    // a photo's caption is its text; a sticker or a voice message has none
    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    pub fn replying_to(&self) -> Option<MessageId> {
        self.replying_to
    }
}

// a press of a button the bot put under one of its messages, with the data the button carries
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Press {
    id: PressId,
    sender: User,
    chat: ChatId,
    message: MessageId,
    data: String,
}

impl Press {
    pub fn id(&self) -> &PressId {
        &self.id
    }

    pub fn sender(&self) -> &User {
        &self.sender
    }

    pub fn chat(&self) -> ChatId {
        self.chat
    }

    pub fn message(&self) -> MessageId {
        self.message
    }

    pub fn data(&self) -> &str {
        &self.data
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chat {
    id: ChatId,
    name: String,
    kind: ChatKind,
}

impl Chat {
    pub fn id(&self) -> ChatId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn kind(&self) -> ChatKind {
        self.kind
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatKind {
    // a person's own chat with the bot
    Private,
    #[serde(alias = "supergroup")]
    Group,
    Channel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct User {
    id: UserId,
    name: String,
    username: Option<String>,
}

impl User {
    pub fn id(&self) -> UserId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    // the @name others find them by, when they took one
    pub fn username(&self) -> Option<&str> {
        self.username.as_deref()
    }
}

#[derive(Deserialize)]
struct NumberedIn {
    update_id: UpdateId,
}

#[derive(Deserialize)]
struct UpdateIn {
    update_id: UpdateId,
    message: Option<MessageIn>,
    callback_query: Option<CallbackQueryIn>,
    my_chat_member: Option<ChatMemberUpdatedIn>,
}

#[derive(Deserialize)]
struct MessageIn {
    message_id: MessageId,
    chat: ChatIn,
    from: Option<UserIn>,
    text: Option<String>,
    caption: Option<String>,
    reply_to_message: Option<RepliedIn>,
}

#[derive(Deserialize)]
struct RepliedIn {
    message_id: MessageId,
}

#[derive(Deserialize)]
struct CallbackQueryIn {
    id: PressId,
    from: UserIn,
    message: Option<PressedIn>,
    data: Option<String>,
}

// the message under which a button was pressed, which Telegram may no longer have in full
#[derive(Deserialize)]
struct PressedIn {
    message_id: MessageId,
    chat: ChatIn,
}

#[derive(Deserialize)]
struct ChatMemberUpdatedIn {
    chat: ChatIn,
    old_chat_member: ChatMemberIn,
    new_chat_member: ChatMemberIn,
}

#[derive(Deserialize)]
struct ChatMemberIn {
    status: String,
}

#[derive(Deserialize)]
struct ChatIn {
    id: ChatId,
    #[serde(rename = "type")]
    kind: ChatKind,
    title: Option<String>,
    first_name: Option<String>,
    last_name: Option<String>,
    username: Option<String>,
}

#[derive(Deserialize)]
struct UserIn {
    id: UserId,
    first_name: String,
    last_name: Option<String>,
    username: Option<String>,
}

impl From<UpdateIn> for Update {
    fn from(update: UpdateIn) -> Self {
        let event = match (update.message, update.callback_query, update.my_chat_member) {
            (Some(message), _, _) => Event::Message(Message::from(message)),
            (None, Some(query), _) => match (query.message, query.data) {
                (Some(pressed), Some(data)) => Event::Press(Press {
                    id: query.id,
                    sender: User::from(query.from),
                    chat: pressed.chat.id,
                    message: pressed.message_id,
                    data,
                }),
                (None, _) | (_, None) => Event::Other,
            },
            (None, None, Some(member)) => {
                let was_out = matches!(member.old_chat_member.status.as_str(), "left" | "kicked");
                let is_in = matches!(
                    member.new_chat_member.status.as_str(),
                    "member" | "administrator"
                );

                match (member.chat.kind, was_out && is_in) {
                    (ChatKind::Group | ChatKind::Channel, true) => {
                        Event::Added(Chat::from(member.chat))
                    }
                    (ChatKind::Private, _) | (_, false) => Event::Other,
                }
            }
            (None, None, None) => Event::Other,
        };

        Self {
            id: update.update_id,
            event,
        }
    }
}

impl From<MessageIn> for Message {
    fn from(message: MessageIn) -> Self {
        Self {
            id: message.message_id,
            chat: Chat::from(message.chat),
            sender: message.from.map(User::from),
            text: message.text.or(message.caption),
            replying_to: message.reply_to_message.map(|replied| replied.message_id),
        }
    }
}

impl From<ChatIn> for Chat {
    fn from(chat: ChatIn) -> Self {
        let person = chat.first_name.map(|first| match chat.last_name {
            Some(last) => format!("{first} {last}"),
            None => first,
        });
        let name = chat
            .title
            .or(person)
            .or(chat.username)
            .unwrap_or_else(|| "a chat without a name".to_owned());

        Self {
            id: chat.id,
            name,
            kind: chat.kind,
        }
    }
}

impl From<UserIn> for User {
    fn from(user: UserIn) -> Self {
        let name = match user.last_name {
            Some(last) => format!("{} {last}", user.first_name),
            None => user.first_name,
        };

        Self {
            id: user.id,
            name,
            username: user.username,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_update_reads_as_a_message_a_press_the_bot_added_to_a_group_or_is_still_taken_by_its_id() {
        let john = json!({"id": 100, "is_bot": false, "first_name": "John", "last_name": "Doe", "username": "johndoe"});
        let johns_chat =
            json!({"id": 100, "type": "private", "first_name": "John", "last_name": "Doe"});
        let bot_left =
            json!({"status": "left", "user": {"id": 1, "is_bot": true, "first_name": "Shopper"}});
        let bot_member =
            json!({"status": "member", "user": {"id": 1, "is_bot": true, "first_name": "Shopper"}});
        let sent = [
            json!({
                "update_id": 1,
                "message": {
                    "message_id": 10,
                    "date": 1_800_000_000,
                    "chat": johns_chat,
                    "from": john,
                    "text": "Not this one, it's too old",
                    "reply_to_message": {"message_id": 9, "date": 1_800_000_000, "chat": johns_chat}
                }
            }),
            json!({
                "update_id": 2,
                "callback_query": {
                    "id": "press-1",
                    "from": john,
                    "chat_instance": "1",
                    "message": {"message_id": 9, "date": 0, "chat": johns_chat},
                    "data": "fits:7"
                }
            }),
            json!({
                "update_id": 3,
                "my_chat_member": {
                    "chat": {"id": -200, "type": "supergroup", "title": "Big sale"},
                    "from": john,
                    "date": 1_800_000_000,
                    "old_chat_member": bot_left,
                    "new_chat_member": bot_member
                }
            }),
            json!({
                "update_id": 4,
                "my_chat_member": {
                    "chat": johns_chat,
                    "from": john,
                    "date": 1_800_000_000,
                    "old_chat_member": {"status": "kicked", "user": {"id": 1, "is_bot": true, "first_name": "Shopper"}},
                    "new_chat_member": bot_member
                }
            }),
            json!({
                "update_id": 5,
                "edited_message": {"message_id": 10, "date": 1_800_000_000, "chat": johns_chat, "text": "Edited"}
            }),
            json!({
                "update_id": 6,
                "message": {"message_id": 11, "date": 1_800_000_000, "chat": {"id": 100, "type": "forum"}}
            }),
        ];

        let read = sent.map(|update| Update::read(update).unwrap());

        let john = User {
            id: UserId::new(100),
            name: "John Doe".to_owned(),
            username: Some("johndoe".to_owned()),
        };
        let johns_chat = Chat {
            id: ChatId::new(100),
            name: "John Doe".to_owned(),
            kind: ChatKind::Private,
        };
        assert_eq!(
            read,
            [
                Update {
                    id: UpdateId::new(1),
                    event: Event::Message(Message {
                        id: MessageId::new(10),
                        chat: johns_chat,
                        sender: Some(john.clone()),
                        text: Some("Not this one, it's too old".to_owned()),
                        replying_to: Some(MessageId::new(9)),
                    }),
                },
                Update {
                    id: UpdateId::new(2),
                    event: Event::Press(Press {
                        id: PressId::new("press-1"),
                        sender: john,
                        chat: ChatId::new(100),
                        message: MessageId::new(9),
                        data: "fits:7".to_owned(),
                    }),
                },
                Update {
                    id: UpdateId::new(3),
                    event: Event::Added(Chat {
                        id: ChatId::new(-200),
                        name: "Big sale".to_owned(),
                        kind: ChatKind::Group,
                    }),
                },
                Update {
                    id: UpdateId::new(4),
                    event: Event::Other,
                },
                Update {
                    id: UpdateId::new(5),
                    event: Event::Other,
                },
                Update {
                    id: UpdateId::new(6),
                    event: Event::Unreadable {
                        reason: "unknown variant `forum`, expected one of `private`, `group`, `supergroup`, \
                                 `channel`"
                            .to_owned(),
                    },
                },
            ]
        );
    }
}
