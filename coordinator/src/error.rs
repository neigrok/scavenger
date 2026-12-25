use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{} doesn't read: {reason}", .path.display())]
    Config { path: PathBuf, reason: String },
    #[error("the shoppers can't be served: {0}")]
    Shoppers(String),
    #[error("the coordinator's database failed: {0}")]
    Store(#[from] sqlx::Error),
    #[error("the coordinator's database can't be brought up to date: {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),
    #[error("what is kept doesn't read: {0}")]
    Kept(#[from] serde_json::Error),
    #[error("Telegram can't be reached: {0}")]
    Unreachable(String),
    #[error("Telegram's answer is no use: {0}")]
    Telegram(String),
    #[error("the coordinator can't serve: {0}")]
    Serve(#[from] std::io::Error),
}
