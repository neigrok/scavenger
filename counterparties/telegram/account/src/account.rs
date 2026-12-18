use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use grammers_client::client::{LoginToken, PasswordToken};
use grammers_client::peer::Peer;
use grammers_client::sender::UpdatesConfiguration;
use grammers_client::session::Session;
use grammers_client::session::types::{PeerKind, PeerRef};
use grammers_client::session::updates::UpdatesLike;
use grammers_client::update::Update;
use grammers_client::{Client, InvocationError, SenderPool, SignInError, tl};
use telegram_actions::telegram::{Joined, Photo, QrLogin, Step, Telegram, TelegramError};
use telegram_domain::chat::{Chat, ChatId};
use telegram_domain::post::{Change, Post, PostNumber};
use telegram_domain::sign_in::{LoginCode, PhoneNumber};
use time::OffsetDateTime;
use tokio::sync::{Mutex, RwLock, mpsc};
use tokio::task::JoinHandle;
use tracing::warn;

use crate::message::MirroredMessage;
use crate::session::StoredSession;

// a page of history, as many as Telegram gives in one request
const PAGE: usize = 100;

pub struct Api {
    id: i32,
    hash: String,
}

impl Api {
    pub fn new(id: i32, hash: &str) -> Self {
        Self {
            id,
            hash: hash.to_owned(),
        }
    }
}

// the counterparty's Telegram account over MTProto, kept in a session file that is the account itself
pub struct TelegramAccount {
    api: Api,
    path: PathBuf,
    // a line serves whoever signed in on it: signing out opens another, and what still runs on the old one fails
    line: RwLock<Arc<Line>>,
}

struct Line {
    client: Client,
    session: Arc<StoredSession>,
    // the connections to Telegram, and the task passing on the account's updates
    runner: Mutex<Option<JoinHandle<()>>>,
    follower: Mutex<Option<JoinHandle<()>>>,
    updates: Mutex<Option<mpsc::Receiver<UpdatesLike>>>,
    peers: Mutex<BTreeMap<ChatId, PeerRef>>,
    login: Mutex<Option<LoginToken>>,
    password: Mutex<Option<PasswordToken>>,
}

impl Line {
    async fn open(api: &Api, session: &Path) -> Result<Self, TelegramError> {
        let opened =
            StoredSession::open(session).await.map_err(|error| TelegramError::Unreachable {
                reason: error.to_string(),
            })?;

        let opened = Arc::new(opened);
        let SenderPool {
            runner,
            handle,
            updates,
        } = SenderPool::new(Arc::clone(&opened), api.id);
        let client = Client::new(handle);
        let runner = tokio::spawn(runner.run());

        Ok(Self {
            client,
            session: opened,
            runner: Mutex::new(Some(runner)),
            follower: Mutex::new(None),
            updates: Mutex::new(Some(updates)),
            peers: Mutex::new(BTreeMap::new()),
            login: Mutex::new(None),
            password: Mutex::new(None),
        })
    }

    async fn peer(&self, chat: &Chat) -> Result<PeerRef, TelegramError> {
        if let Some(peer) = self.peers.lock().await.get(&chat.id()) {
            return Ok(*peer);
        }

        let unknown = || TelegramError::UnknownChat {
            username: chat.username().to_owned(),
        };

        let resolved = self.client.resolve_username(chat.username()).await.map_err(unreachable)?;
        let peer = resolved
            .ok_or_else(unknown)?
            .to_ref()
            .await
            .map_err(|error| TelegramError::Unreachable {
                reason: format!(
                    "@{} can't be looked up in the session: {error}",
                    chat.username()
                ),
            })?
            .ok_or_else(unknown)?;

        self.peers.lock().await.insert(chat.id(), peer);

        Ok(peer)
    }

    async fn password_needed(&self) -> Result<Step, TelegramError> {
        let password = self
            .client
            .invoke(&tl::functions::account::GetPassword {})
            .await
            .map_err(unreachable)?;
        let token = PasswordToken::new(password.into());
        let hint = token.hint().map(str::to_owned);

        *self.password.lock().await = Some(token);

        Ok(Step::PasswordNeeded { hint })
    }
}

impl TelegramAccount {
    pub async fn open(api: Api, session: &Path) -> Result<Self, TelegramError> {
        let line = Line::open(&api, session).await?;

        Ok(Self {
            api,
            path: session.to_owned(),
            line: RwLock::new(Arc::new(line)),
        })
    }

    // passes on what happens in the account's groups and channels as it happens, until it signs out;
    // an account followed already goes on as it was
    pub async fn follow(&self, changes: mpsc::Sender<Change>) -> Result<(), TelegramError> {
        let line = self.line().await;
        let mut follower = line.follower.lock().await;

        if follower.is_some() {
            return Ok(());
        }

        let Some(updates) = line.updates.lock().await.take() else {
            return Err(TelegramError::Unreachable {
                reason: "the account's updates were taken by a start that failed: they come back with a restart"
                    .to_owned(),
            });
        };

        let mut stream = line
            .client
            .stream_updates(updates, UpdatesConfiguration { catch_up: true })
            .await
            .map_err(|error| TelegramError::Unreachable {
                reason: format!("the updates can't be followed: {error}"),
            })?;

        *follower = Some(tokio::spawn(async move {
            loop {
                let update = match stream.next().await {
                    Ok(update) => update,
                    Err(error) => {
                        warn!(%error, "an update can't be read");
                        tokio::time::sleep(Duration::from_secs(5)).await;
                        continue;
                    }
                };

                let change = match update {
                    Update::NewMessage(message) | Update::MessageEdited(message)
                        if message.peer_id().kind() == PeerKind::User =>
                    {
                        continue;
                    }
                    Update::NewMessage(message) => {
                        let chat = ChatId::new(message.peer_id().bare_id_unchecked());

                        Change::Posted(MirroredMessage::new(&message).post(chat))
                    }
                    Update::MessageEdited(message) => {
                        let chat = ChatId::new(message.peer_id().bare_id_unchecked());

                        Change::Edited(MirroredMessage::new(&message).post(chat))
                    }
                    Update::MessageDeleted(deletion) => {
                        // a deletion in a private chat or a small group names no chat: none the counterparty watches
                        let Some(chat) = deletion.channel_id() else {
                            continue;
                        };

                        Change::Deleted {
                            chat: ChatId::new(chat),
                            numbers: deletion
                                .messages()
                                .iter()
                                .map(|number| PostNumber::new(*number))
                                .collect(),
                        }
                    }
                    Update::CallbackQuery(_)
                    | Update::InlineQuery(_)
                    | Update::InlineSend(_)
                    | Update::GuestChatQuery(_)
                    | Update::Raw(_) => continue,
                    #[allow(clippy::wildcard_enum_match_arm)]
                    _ => continue,
                };

                if changes.send(change).await.is_err() {
                    return;
                }

                if let Err(error) = stream.sync_update_state().await {
                    warn!(%error, "the updates' state can't be saved, so a restart may miss some");
                }
            }
        }));

        Ok(())
    }

    // signs the account out at Telegram, where the session leaves the account's devices, and forgets it here:
    // what is left is the session, empty, and a new line for the next account to sign in on
    pub async fn sign_out(&self) -> Result<(), TelegramError> {
        let line = self.line().await;

        match line.client.sign_out().await {
            Ok(_) => {}
            // signed out already: from the account's devices, or by Telegram
            Err(InvocationError::Rpc(error)) if error.code == 401 => {}
            Err(error) => return Err(unreachable(error)),
        }

        // each task is waited for, so none writes to the session after it is emptied
        if let Some(follower) = line.follower.lock().await.take() {
            follower.abort();

            if let Err(error) = follower.await
                && !error.is_cancelled()
            {
                warn!(%error, "the signed-out account's updates ended badly");
            }
        }

        line.client.disconnect();

        if let Some(runner) = line.runner.lock().await.take()
            && let Err(error) = runner.await
        {
            warn!(%error, "the signed-out account's connections ended badly");
        }

        line.session.forget().await.map_err(|error| TelegramError::Unreachable {
            reason: error.to_string(),
        })?;

        let opened = Line::open(&self.api, &self.path).await?;
        *self.line.write().await = Arc::new(opened);

        Ok(())
    }

    async fn line(&self) -> Arc<Line> {
        Arc::clone(&*self.line.read().await)
    }

    async fn export_login(&self) -> Result<tl::enums::auth::LoginToken, InvocationError> {
        let line = self.line().await;
        let export = tl::functions::auth::ExportLoginToken {
            api_id: self.api.id,
            api_hash: self.api.hash.clone(),
            except_ids: Vec::new(),
        };

        line.client.invoke(&export).await
    }
}

#[async_trait]
impl Telegram for TelegramAccount {
    async fn signed_in_as(&self) -> Result<Option<String>, TelegramError> {
        let line = self.line().await;
        let me = match line.client.get_me().await {
            Ok(me) => me,
            Err(InvocationError::Rpc(error)) if error.code == 401 => return Ok(None),
            Err(error) => return Err(unreachable(error)),
        };

        match me.username() {
            Some(username) => Ok(Some(format!("{} (@{username})", me.full_name()))),
            None => Ok(Some(me.full_name())),
        }
    }

    async fn qr_login(&self) -> Result<QrLogin, TelegramError> {
        match self.export_login().await.map_err(unreachable)? {
            tl::enums::auth::LoginToken::Token(token) => {
                let link = format!("tg://login?token={}", URL_SAFE_NO_PAD.encode(&token.token));
                let expires_at = OffsetDateTime::from_unix_timestamp(i64::from(token.expires))
                    .unwrap_or_else(|_| OffsetDateTime::now_utc());

                Ok(QrLogin::new(&link, expires_at))
            }
            tl::enums::auth::LoginToken::MigrateTo(_) | tl::enums::auth::LoginToken::Success(_) => {
                Err(TelegramError::SignInRefused {
                    reason:
                        "Telegram answered a request for a new code with a login nobody scanned"
                            .to_owned(),
                })
            }
        }
    }

    async fn await_scan(&self, login: &QrLogin) -> Result<Step, TelegramError> {
        let line = self.line().await;
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;

            let exported = match self.export_login().await {
                Ok(exported) => exported,
                Err(error) if error.is("SESSION_PASSWORD_NEEDED") => {
                    return line.password_needed().await;
                }
                Err(error) => return Err(unreachable(error)),
            };

            let step = match exported {
                tl::enums::auth::LoginToken::Success(_) => return Ok(Step::SignedIn),
                tl::enums::auth::LoginToken::MigrateTo(step) => step,
                tl::enums::auth::LoginToken::Token(_)
                    if OffsetDateTime::now_utc() >= login.expires_at() =>
                {
                    return Ok(Step::Expired);
                }
                tl::enums::auth::LoginToken::Token(_) => continue,
            };

            // the account lives in another datacenter: the session moves there before the login is taken
            line.session.set_home_dc_id(step.dc_id).await.map_err(|error| {
                TelegramError::Unreachable {
                    reason: format!(
                        "the session can't move to datacenter {}: {error}",
                        step.dc_id
                    ),
                }
            })?;

            let import = tl::functions::auth::ImportLoginToken { token: step.token };

            return match line.client.invoke_in_dc(step.dc_id, &import).await {
                Ok(tl::enums::auth::LoginToken::Success(_)) => Ok(Step::SignedIn),
                Ok(
                    tl::enums::auth::LoginToken::Token(_)
                    | tl::enums::auth::LoginToken::MigrateTo(_),
                ) => Err(TelegramError::SignInRefused {
                    reason: format!("datacenter {} didn't take the scanned code", step.dc_id),
                }),
                Err(error) if error.is("SESSION_PASSWORD_NEEDED") => line.password_needed().await,
                Err(error) => Err(unreachable(error)),
            };
        }
    }

    async fn send_code(&self, phone: &PhoneNumber) -> Result<(), TelegramError> {
        let line = self.line().await;
        let token = match line.client.request_login_code(phone.value(), &self.api.hash).await {
            Ok(token) => token,
            Err(InvocationError::Rpc(error)) => {
                return Err(TelegramError::SignInRefused {
                    reason: format!("{} for {}", error.name, phone.value()),
                });
            }
            Err(error) => return Err(unreachable(error)),
        };

        *line.login.lock().await = Some(token);

        Ok(())
    }

    async fn enter_code(&self, code: &LoginCode) -> Result<Step, TelegramError> {
        let line = self.line().await;
        let login = line.login.lock().await;

        let Some(token) = login.as_ref() else {
            return Err(TelegramError::SignInRefused {
                reason: "no code was sent to the account yet".to_owned(),
            });
        };

        match line.client.sign_in(token, code.value()).await {
            Ok(_) => Ok(Step::SignedIn),
            Err(SignInError::PasswordRequired(password)) => {
                let hint = password.hint().map(str::to_owned);

                *line.password.lock().await = Some(password);

                Ok(Step::PasswordNeeded { hint })
            }
            Err(SignInError::InvalidCode) => Err(TelegramError::SignInRefused {
                reason: "the code is wrong or expired".to_owned(),
            }),
            Err(SignInError::SignUpRequired) => Err(TelegramError::SignInRefused {
                reason: "the number has no Telegram account: sign it up in an official app first"
                    .to_owned(),
            }),
            Err(SignInError::InvalidPassword(_)) => Err(TelegramError::SignInRefused {
                reason: "Telegram asked for a password before the code".to_owned(),
            }),
            Err(SignInError::Other(error)) => Err(unreachable(error)),
        }
    }

    async fn enter_password(&self, password: &str) -> Result<(), TelegramError> {
        let line = self.line().await;
        let kept = line.password.lock().await.take();

        let token = match kept {
            Some(token) => token,
            None => {
                let fetched = line
                    .client
                    .invoke(&tl::functions::account::GetPassword {})
                    .await
                    .map_err(unreachable)?;

                PasswordToken::new(fetched.into())
            }
        };

        match line.client.check_password(token, password.as_bytes()).await {
            Ok(_) => Ok(()),
            Err(SignInError::InvalidPassword(token)) => {
                *line.password.lock().await = Some(token);

                Err(TelegramError::SignInRefused {
                    reason: "the password is wrong".to_owned(),
                })
            }
            Err(SignInError::Other(error)) => Err(unreachable(error)),
            Err(
                error @ (SignInError::SignUpRequired
                | SignInError::PasswordRequired(_)
                | SignInError::InvalidCode),
            ) => Err(TelegramError::SignInRefused {
                reason: error.to_string(),
            }),
        }
    }

    async fn join(&self, username: &str) -> Result<Joined, TelegramError> {
        let line = self.line().await;
        let username = username.trim_start_matches('@');
        let unknown = || TelegramError::UnknownChat {
            username: username.to_owned(),
        };

        let resolved = line.client.resolve_username(username).await.map_err(unreachable)?;
        let peer = resolved.ok_or_else(unknown)?;

        match &peer {
            Peer::User(_) | Peer::Community(_) => {
                return Err(TelegramError::NotAChat {
                    username: username.to_owned(),
                });
            }
            Peer::Group(_) | Peer::Channel(_) => {}
        }

        let chat = Chat::new(
            ChatId::new(peer.id().bare_id_unchecked()),
            username,
            peer.name().unwrap_or(username),
        );
        let peer_ref = peer
            .to_ref()
            .await
            .map_err(|error| TelegramError::Unreachable {
                reason: format!("@{username} can't be looked up in the session: {error}"),
            })?
            .ok_or_else(unknown)?;

        let joined = match line.client.join_chat(peer_ref).await {
            Ok(_) => Joined::Member(chat),
            Err(error) if error.is("USER_ALREADY_PARTICIPANT") => Joined::Member(chat),
            // the chat's admins let members in: the request waits for one of them, as it did if asked before
            Err(error) if error.is("INVITE_REQUEST_SENT") => Joined::Requested(chat),
            Err(error) => {
                return Err(TelegramError::Unjoinable {
                    username: username.to_owned(),
                    reason: error.to_string(),
                });
            }
        };

        line.peers.lock().await.insert(joined.chat().id(), peer_ref);

        Ok(joined)
    }

    async fn page(
        &self,
        chat: &Chat,
        before: Option<PostNumber>,
    ) -> Result<Vec<Post>, TelegramError> {
        let line = self.line().await;
        let peer = line.peer(chat).await?;
        let mut messages = line.client.iter_messages(peer).limit(PAGE);

        if let Some(before) = before {
            messages = messages.offset_id(before.value());
        }

        let mut page = Vec::new();

        while let Some(message) = messages.next().await.map_err(unreachable)? {
            page.push(MirroredMessage::new(&message).post(chat.id()));
        }

        Ok(page)
    }

    async fn photos(
        &self,
        chat: &Chat,
        numbers: &[PostNumber],
    ) -> Result<Vec<Photo>, TelegramError> {
        let line = self.line().await;
        if numbers.is_empty() {
            return Ok(Vec::new());
        }

        let peer = line.peer(chat).await?;
        let ids = numbers.iter().map(|number| number.value()).collect::<Vec<_>>();
        let messages = line.client.get_messages_by_id(peer, &ids).await.map_err(unreachable)?;

        let mut photos = Vec::new();

        for message in messages.into_iter().flatten() {
            let Some(media) = message.media() else {
                continue;
            };

            let mut download = line.client.iter_download(&media);
            let mut jpeg = Vec::new();

            while let Some(chunk) = download.next().await.map_err(unreachable)? {
                jpeg.extend(chunk);
            }

            photos.push(Photo::new(PostNumber::new(message.id()), jpeg));
        }

        Ok(photos)
    }
}

fn unreachable(error: InvocationError) -> TelegramError {
    TelegramError::Unreachable {
        reason: error.to_string(),
    }
}
