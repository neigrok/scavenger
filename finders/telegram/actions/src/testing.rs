use std::collections::{BTreeMap, VecDeque};

use async_trait::async_trait;
use finder::broker::{Budget, Order, OrderId};
use telegram_domain::ad::{Ad, AdKind, Item};
use telegram_domain::answer::Answer;
use telegram_domain::category::Category;
use telegram_domain::chat::{Chat, ChatId};
use telegram_domain::money::{Currency, Price};
use telegram_domain::post::{AlbumId, Post, PostId, PostNumber};
use telegram_domain::reading::{AdReading, OrderReading};
use telegram_domain::sign_in::{LoginCode, PhoneNumber};
use time::OffsetDateTime;
use time::macros::datetime;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::reader::{AdReader, OrderReader, ReaderError};
use crate::repositories::{
    AdRepository, AnswerRepository, ChatRepository, PostRepository, StoreError,
};
use crate::telegram::{Joined, Photo, QrLogin, Step, Telegram, TelegramError};

pub fn watched_chat() -> Chat {
    Chat::new(ChatId::new(1), "fleamarket", "Flea market")
}

pub fn post(chat: i64, number: i32) -> Post {
    Post::new(
        PostId::new(ChatId::new(chat), PostNumber::new(number)),
        datetime!(2026-12-13 10:00 UTC),
        None,
        "Продаю угловой диван, 500 AED",
    )
}

pub fn sofa_ad(post: &Post, amount: u64) -> Ad {
    let Ok(aed) = Currency::new("AED") else {
        unreachable!("AED is a currency code");
    };
    let price = Price::new(amount, aed);
    let sofa = Item::new(
        "Grey corner sofa",
        Category::Furniture,
        vec!["sofa".to_owned(), "couch".to_owned()],
        Some(price),
    );

    Ad::new(
        post,
        AdReading::new(post.id(), AdKind::Sale, vec![sofa], "{}"),
    )
}

pub fn order_id(number: u128) -> OrderId {
    OrderId::new(Uuid::from_u128(number))
}

pub fn order(number: u128, budget: Option<(&str, &str)>) -> Order {
    Order::new(
        order_id(number),
        r#"{"category":"other","want":"a sofa"}"#,
        budget.map(|(amount, currency)| Budget::new(amount, currency)),
        datetime!(2026-12-20 0:00 UTC),
    )
}

// a Telegram account in memory: chats to join, one chat's posts to page through, and a scripted sign-in
#[derive(Default)]
pub struct FakeTelegram {
    pub account: Mutex<Option<String>>,
    pub chats: Mutex<Vec<Chat>>,
    // the chats whose admins let members in: joining one sends a request
    pub requested: Mutex<Vec<String>>,
    pub posts: Mutex<Vec<Post>>,
    pub scans: Mutex<VecDeque<Step>>,
    pub password_hint: Mutex<Option<String>>,
    pub codes: Mutex<Vec<String>>,
    pub passwords: Mutex<Vec<String>>,
}

impl FakeTelegram {
    pub fn new() -> Self {
        Self {
            account: Mutex::new(Some("John Doe (@johndoe)".to_owned())),
            ..Self::default()
        }
    }

    pub fn signed_out() -> Self {
        Self::default()
    }
}

#[async_trait]
impl Telegram for FakeTelegram {
    async fn signed_in_as(&self) -> Result<Option<String>, TelegramError> {
        Ok(self.account.lock().await.clone())
    }

    async fn qr_login(&self) -> Result<QrLogin, TelegramError> {
        Ok(QrLogin::new(
            "tg://login?token=c2NhbiBtZQ",
            datetime!(2026-12-13 10:00:30 UTC),
        ))
    }

    async fn await_scan(&self, _login: &QrLogin) -> Result<Step, TelegramError> {
        let step = self.scans.lock().await.pop_front().unwrap_or(Step::Expired);

        if step == Step::SignedIn {
            *self.account.lock().await = Some("John Doe (@johndoe)".to_owned());
        }

        Ok(step)
    }

    async fn send_code(&self, _phone: &PhoneNumber) -> Result<(), TelegramError> {
        Ok(())
    }

    async fn enter_code(&self, code: &LoginCode) -> Result<Step, TelegramError> {
        self.codes.lock().await.push(code.value().to_owned());

        match self.password_hint.lock().await.clone() {
            Some(hint) => Ok(Step::PasswordNeeded { hint: Some(hint) }),
            None => {
                *self.account.lock().await = Some("John Doe (@johndoe)".to_owned());

                Ok(Step::SignedIn)
            }
        }
    }

    async fn enter_password(&self, password: &str) -> Result<(), TelegramError> {
        self.passwords.lock().await.push(password.to_owned());
        *self.account.lock().await = Some("John Doe (@johndoe)".to_owned());

        Ok(())
    }

    async fn join(&self, username: &str) -> Result<Joined, TelegramError> {
        let username = username.trim_start_matches('@');
        let chats = self.chats.lock().await;

        let Some(chat) = chats.iter().find(|chat| chat.username() == username).cloned() else {
            return Err(TelegramError::UnknownChat {
                username: username.to_owned(),
            });
        };

        if self.requested.lock().await.iter().any(|requested| requested == username) {
            return Ok(Joined::Requested(chat));
        }

        Ok(Joined::Member(chat))
    }

    async fn page(
        &self,
        chat: &Chat,
        before: Option<PostNumber>,
    ) -> Result<Vec<Post>, TelegramError> {
        let posts = self.posts.lock().await;
        let mut page = posts
            .iter()
            .filter(|post| post.id().chat() == chat.id())
            .filter(|post| before.is_none_or(|before| post.id().number() < before))
            .cloned()
            .collect::<Vec<_>>();

        page.sort_by_key(|post| std::cmp::Reverse(post.id().number()));
        page.truncate(100);

        Ok(page)
    }

    async fn photos(
        &self,
        _chat: &Chat,
        numbers: &[PostNumber],
    ) -> Result<Vec<Photo>, TelegramError> {
        Ok(numbers.iter().map(|number| Photo::new(*number, vec![0xFF, 0xD8, 0xFF])).collect())
    }
}

#[derive(Default)]
pub struct FakeChats {
    pub chats: Mutex<BTreeMap<ChatId, Chat>>,
}

impl FakeChats {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl ChatRepository for FakeChats {
    async fn put(&self, chat: &Chat) -> Result<(), StoreError> {
        self.chats.lock().await.insert(chat.id(), chat.clone());

        Ok(())
    }

    async fn find(&self, id: ChatId) -> Result<Option<Chat>, StoreError> {
        Ok(self.chats.lock().await.get(&id).cloned())
    }

    async fn all(&self) -> Result<Vec<Chat>, StoreError> {
        Ok(self.chats.lock().await.values().cloned().collect())
    }
}

#[derive(Default)]
pub struct FakePosts {
    pub posts: Mutex<BTreeMap<PostId, Post>>,
}

impl FakePosts {
    pub fn new() -> Self {
        Self::default()
    }

    async fn chat_posts(&self, chat: ChatId) -> Vec<Post> {
        let posts = self.posts.lock().await;

        posts.values().filter(|post| post.id().chat() == chat).cloned().collect()
    }
}

#[async_trait]
impl PostRepository for FakePosts {
    async fn put_all(&self, posts: &[Post]) -> Result<(), StoreError> {
        let mut stored = self.posts.lock().await;

        for post in posts {
            stored.insert(post.id(), post.clone());
        }

        Ok(())
    }

    async fn find(&self, id: PostId) -> Result<Option<Post>, StoreError> {
        Ok(self.posts.lock().await.get(&id).cloned())
    }

    async fn find_all(
        &self,
        chat: ChatId,
        numbers: &[PostNumber],
    ) -> Result<Vec<Post>, StoreError> {
        let posts = self.chat_posts(chat).await;

        Ok(posts.into_iter().filter(|post| numbers.contains(&post.id().number())).collect())
    }

    async fn album(&self, chat: ChatId, album: AlbumId) -> Result<Vec<Post>, StoreError> {
        let posts = self.chat_posts(chat).await;

        Ok(posts.into_iter().filter(|post| post.album() == Some(album)).collect())
    }

    async fn newest(&self, chat: ChatId) -> Result<Option<PostNumber>, StoreError> {
        Ok(self.chat_posts(chat).await.iter().map(|post| post.id().number()).max())
    }

    async fn oldest(&self, chat: ChatId) -> Result<Option<PostNumber>, StoreError> {
        Ok(self.chat_posts(chat).await.iter().map(|post| post.id().number()).min())
    }

    async fn count(&self, chat: ChatId) -> Result<u64, StoreError> {
        Ok(self.chat_posts(chat).await.len() as u64)
    }

    async fn posted_since(&self, since: OffsetDateTime) -> Result<Vec<Post>, StoreError> {
        let posts = self.posts.lock().await;

        Ok(posts.values().filter(|post| post.posted_at() >= since).cloned().collect())
    }

    async fn search(&self, words: &str, limit: u32) -> Result<Vec<Post>, StoreError> {
        let posts = self.posts.lock().await;

        Ok(posts
            .values()
            .filter(|post| post.text().contains(words))
            .take(limit as usize)
            .cloned()
            .collect())
    }
}

#[derive(Default)]
pub struct FakeAds {
    pub ads: Mutex<BTreeMap<PostId, Ad>>,
}

impl FakeAds {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl AdRepository for FakeAds {
    async fn put_all(&self, ads: &[Ad]) -> Result<(), StoreError> {
        let mut stored = self.ads.lock().await;

        for ad in ads {
            stored.insert(ad.post(), ad.clone());
        }

        Ok(())
    }

    async fn find(&self, post: PostId) -> Result<Option<Ad>, StoreError> {
        Ok(self.ads.lock().await.get(&post).cloned())
    }

    async fn posted_since(&self, since: OffsetDateTime) -> Result<Vec<Ad>, StoreError> {
        let ads = self.ads.lock().await;

        Ok(ads.values().filter(|ad| ad.posted_at() >= since).cloned().collect())
    }
}

#[derive(Default)]
pub struct FakeAnswers {
    pub answers: Mutex<BTreeMap<OrderId, Answer>>,
}

impl FakeAnswers {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl AnswerRepository for FakeAnswers {
    async fn find(&self, order: OrderId) -> Result<Option<Answer>, StoreError> {
        Ok(self.answers.lock().await.get(&order).cloned())
    }

    async fn keep(&self, order: OrderId, answer: &Answer) -> Result<(), StoreError> {
        self.answers.lock().await.insert(order, answer.clone());

        Ok(())
    }
}

// reads the given posts as selling a sofa, and says nothing of the rest
pub struct ScriptedAdReader {
    selling: Vec<PostId>,
    pub batches: Mutex<Vec<usize>>,
}

impl ScriptedAdReader {
    pub fn selling_only(selling: &[PostId]) -> Self {
        Self {
            selling: selling.to_vec(),
            batches: Mutex::new(Vec::new()),
        }
    }
}

#[async_trait]
impl AdReader for ScriptedAdReader {
    async fn read(&self, posts: &[Post]) -> Result<Vec<AdReading>, ReaderError> {
        self.batches.lock().await.push(posts.len());

        let selling = posts.iter().filter(|post| self.selling.contains(&post.id()));

        Ok(selling.map(|post| AdReading::new(post.id(), AdKind::Sale, Vec::new(), "{}")).collect())
    }
}

// reads every order as a search for a sofa
pub struct ScriptedOrderReader {
    reading: OrderReading,
    pub reads: Mutex<u32>,
}

impl ScriptedOrderReader {
    pub fn sofas() -> Self {
        Self {
            reading: OrderReading::Search {
                categories: vec![Category::Furniture],
                words: vec!["sofa".to_owned()],
                max_price: None,
                caveats: Vec::new(),
            },
            reads: Mutex::new(0),
        }
    }
}

#[async_trait]
impl OrderReader for ScriptedOrderReader {
    async fn read(&self, _order: &Order) -> Result<OrderReading, ReaderError> {
        *self.reads.lock().await += 1;

        Ok(self.reading.clone())
    }
}
