use async_trait::async_trait;
use telegram_domain::chat::Chat;
use telegram_domain::post::{Post, PostNumber};
use telegram_domain::sign_in::{LoginCode, PhoneNumber};
use time::OffsetDateTime;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TelegramError {
    #[error("Telegram can't be reached: {reason}")]
    Unreachable { reason: String },
    #[error("Telegram refused the sign-in: {reason}")]
    SignInRefused { reason: String },
    #[error("Telegram knows no chat called @{username}")]
    UnknownChat { username: String },
    #[error("@{username} is a person, not a group or a channel")]
    NotAChat { username: String },
    #[error("the account can't join @{username}: {reason}")]
    Unjoinable { username: String, reason: String },
}

// a code to scan with a phone already signed in, standing until Telegram voids it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QrLogin {
    link: String,
    expires_at: OffsetDateTime,
}

impl QrLogin {
    pub fn new(link: &str, expires_at: OffsetDateTime) -> Self {
        Self {
            link: link.to_owned(),
            expires_at,
        }
    }

    pub fn link(&self) -> &str {
        &self.link
    }

    pub fn expires_at(&self) -> OffsetDateTime {
        self.expires_at
    }
}

// where a sign-in step left the account
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    SignedIn,
    PasswordNeeded { hint: Option<String> },
    // the code to scan expired unscanned
    Expired,
}

// how the account stands in a chat it set out to join
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Joined {
    // the chat's posts reach the account as they're written
    Member(Chat),
    // the chat's admins let members in: until one does, its history is read, but nothing comes live
    Requested(Chat),
}

impl Joined {
    pub fn chat(&self) -> &Chat {
        match self {
            Joined::Member(chat) | Joined::Requested(chat) => chat,
        }
    }

    pub fn with_chat(self, chat: Chat) -> Self {
        match self {
            Joined::Member(_) => Joined::Member(chat),
            Joined::Requested(_) => Joined::Requested(chat),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Photo {
    number: PostNumber,
    jpeg: Vec<u8>,
}

impl Photo {
    pub fn new(number: PostNumber, jpeg: Vec<u8>) -> Self {
        Self { number, jpeg }
    }

    pub fn number(&self) -> PostNumber {
        self.number
    }

    pub fn jpeg(&self) -> &[u8] {
        &self.jpeg
    }
}

// the counterparty's own Telegram account: a person's account, reading chats as its owner would
#[async_trait]
pub trait Telegram: Send + Sync {
    // the account's name, while one is signed in
    async fn signed_in_as(&self) -> Result<Option<String>, TelegramError>;

    async fn qr_login(&self) -> Result<QrLogin, TelegramError>;

    async fn await_scan(&self, login: &QrLogin) -> Result<Step, TelegramError>;

    async fn send_code(&self, phone: &PhoneNumber) -> Result<(), TelegramError>;

    async fn enter_code(&self, code: &LoginCode) -> Result<Step, TelegramError>;

    async fn enter_password(&self, password: &str) -> Result<(), TelegramError>;

    // the chat with this @username, joined so its posts reach the account as they're written
    async fn join(&self, username: &str) -> Result<Joined, TelegramError>;

    // up to a hundred posts, newest first, before the given number or from the chat's newest
    async fn page(
        &self,
        chat: &Chat,
        before: Option<PostNumber>,
    ) -> Result<Vec<Post>, TelegramError>;

    async fn photos(
        &self,
        chat: &Chat,
        numbers: &[PostNumber],
    ) -> Result<Vec<Photo>, TelegramError>;
}
