use telegram_actions::repositories::{ChatRepository, PostRepository};
use telegram_store::Database;
use time::format_description::well_known::Rfc3339;

use crate::config::Settings;
use crate::error::Error;

pub async fn run(settings: &Settings, words: &str, limit: u32) -> Result<(), Error> {
    let database = Database::open(&settings.database()).await?;
    let found = database.posts().search(words, limit).await?;
    let chats = database.chats().all().await?;

    for post in found {
        let username = chats
            .iter()
            .find(|chat| chat.id() == post.id().chat())
            .map_or("unknown", |chat| chat.username());
        let posted_at = post.posted_at().format(&Rfc3339).unwrap_or_default();
        let text = post.text().replace('\n', " ");

        println!(
            "https://t.me/{username}/{}  {posted_at}  {text}",
            post.id().number()
        );
    }

    Ok(())
}
