use clients::clients_file::ClientsFileError;
use counterparty::taking::broker::BrokerError;
use operator::OperatorError;
use telegram_actions::account::sign_in::SignInError;
use telegram_actions::chats::watch_chats::WatchChatsError;
use telegram_actions::repositories::StoreError;
use telegram_actions::telegram::TelegramError;
use telegram_bot::bot::BotError;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the config at {path} can't be read: {reason}")]
    Config { path: String, reason: String },
    #[error("no {key} in {path}")]
    Missing { key: &'static str, path: String },
    #[error(
        "no operator_chat in {path}: write to the bot, then `cargo run -p telegram -- bot-chats` prints \
         your chat's id"
    )]
    NoOperatorChat { path: String },
    #[error("no chats to watch: list their usernames in {path}, as chats = [\"baraholkadubae\"]")]
    NoChats { path: String },
    #[error(transparent)]
    Clients(#[from] ClientsFileError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Telegram(#[from] TelegramError),
    #[error(transparent)]
    SignIn(#[from] SignInError),
    #[error(transparent)]
    WatchChats(#[from] WatchChatsError),
    #[error(transparent)]
    Broker(#[from] BrokerError),
    #[error("the bot can't reach the operator: {0}")]
    Operator(#[from] OperatorError),
    #[error(transparent)]
    Bot(#[from] BotError),
    #[error("the counterparty can't listen for the signals that stop it: {0}")]
    Signals(#[from] std::io::Error),
}
