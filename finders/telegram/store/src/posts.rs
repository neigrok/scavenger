use async_trait::async_trait;
use sqlx::{QueryBuilder, Sqlite, SqlitePool};
use telegram_actions::repositories::{PostRepository, StoreError};
use telegram_domain::chat::ChatId;
use telegram_domain::post::{AlbumId, MediaKind, Post, PostId, PostNumber, Sender};
use time::OffsetDateTime;

pub struct PostStore {
    pool: SqlitePool,
}

#[derive(sqlx::FromRow)]
struct PostRow {
    chat_id: i64,
    number: i32,
    posted_at: i64,
    sender_id: Option<i64>,
    sender_name: Option<String>,
    text: String,
    reply_to: Option<i32>,
    forwarded_from: Option<String>,
    edited_at: Option<i64>,
    media: Option<String>,
    album_id: Option<i64>,
    deleted_at: Option<i64>,
}

impl PostRow {
    fn into_post(self) -> Result<Post, StoreError> {
        let id = PostId::new(ChatId::new(self.chat_id), PostNumber::new(self.number));
        let unreadable = |reason: String| {
            StoreError::new(
                &format!("read post {}/{}", self.chat_id, self.number),
                &reason,
            )
        };
        let moment = |seconds: i64| {
            OffsetDateTime::from_unix_timestamp(seconds)
                .map_err(|error| unreadable(error.to_string()))
        };

        let sender = self.sender_id.map(|sender| Sender::new(sender, self.sender_name.clone()));
        let mut post = Post::new(id, moment(self.posted_at)?, sender, &self.text);

        if let Some(reply_to) = self.reply_to {
            post = post.with_reply_to(PostNumber::new(reply_to));
        }

        if let Some(forwarded_from) = &self.forwarded_from {
            post = post.with_forwarded_from(forwarded_from);
        }

        if let Some(edited_at) = self.edited_at {
            post = post.with_edited_at(moment(edited_at)?);
        }

        if let Some(media) = &self.media {
            let kind = MediaKind::named(media)
                .ok_or_else(|| unreadable(format!("a media of \"{media}\"")))?;
            post = post.with_media(kind);
        }

        if let Some(album) = self.album_id {
            post = post.with_album(AlbumId::new(album));
        }

        if let Some(deleted_at) = self.deleted_at {
            post = post.with_deleted_at(moment(deleted_at)?);
        }

        Ok(post)
    }
}

impl PostStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    async fn fetch(
        &self,
        doing: &str,
        mut query: QueryBuilder<Sqlite>,
    ) -> Result<Vec<Post>, StoreError> {
        let rows = query
            .build_query_as::<PostRow>()
            .fetch_all(&self.pool)
            .await
            .map_err(|error| StoreError::new(doing, &error.to_string()))?;

        rows.into_iter().map(PostRow::into_post).collect()
    }
}

#[async_trait]
impl PostRepository for PostStore {
    async fn put_all(&self, posts: &[Post]) -> Result<(), StoreError> {
        let failed = |error: sqlx::Error| StoreError::new("put posts", &error.to_string());
        let mut transaction = self.pool.begin().await.map_err(failed)?;

        for post in posts {
            sqlx::query(
                "INSERT INTO posts (chat_id, number, posted_at, sender_id, sender_name, text, reply_to, \
                 forwarded_from, edited_at, media, album_id, deleted_at) \
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
                 ON CONFLICT (chat_id, number) DO UPDATE SET posted_at = excluded.posted_at, \
                 sender_id = excluded.sender_id, sender_name = excluded.sender_name, text = excluded.text, \
                 reply_to = excluded.reply_to, forwarded_from = excluded.forwarded_from, \
                 edited_at = excluded.edited_at, media = excluded.media, album_id = excluded.album_id, \
                 deleted_at = excluded.deleted_at",
            )
            .bind(post.id().chat().value())
            .bind(post.id().number().value())
            .bind(post.posted_at().unix_timestamp())
            .bind(post.sender().map(|sender| sender.id()))
            .bind(post.sender().and_then(|sender| sender.name()))
            .bind(post.text())
            .bind(post.reply_to().map(|reply_to| reply_to.value()))
            .bind(post.forwarded_from())
            .bind(post.edited_at().map(|edited_at| edited_at.unix_timestamp()))
            .bind(post.media().map(|media| media.name()))
            .bind(post.album().map(|album| album.value()))
            .bind(post.deleted_at().map(|deleted_at| deleted_at.unix_timestamp()))
            .execute(&mut *transaction)
            .await
            .map_err(failed)?;
        }

        transaction.commit().await.map_err(failed)?;

        Ok(())
    }

    async fn find(&self, id: PostId) -> Result<Option<Post>, StoreError> {
        let mut query = QueryBuilder::new("SELECT * FROM posts WHERE chat_id = ");
        query.push_bind(id.chat().value()).push(" AND number = ").push_bind(id.number().value());

        let found = self.fetch("find a post", query).await?;

        Ok(found.into_iter().next())
    }

    async fn find_all(
        &self,
        chat: ChatId,
        numbers: &[PostNumber],
    ) -> Result<Vec<Post>, StoreError> {
        if numbers.is_empty() {
            return Ok(Vec::new());
        }

        let mut query = QueryBuilder::new("SELECT * FROM posts WHERE chat_id = ");
        query.push_bind(chat.value()).push(" AND number IN (");

        let mut listed = query.separated(", ");
        for number in numbers {
            listed.push_bind(number.value());
        }

        query.push(") ORDER BY number");

        self.fetch("find posts", query).await
    }

    async fn album(&self, chat: ChatId, album: AlbumId) -> Result<Vec<Post>, StoreError> {
        let mut query = QueryBuilder::new("SELECT * FROM posts WHERE chat_id = ");
        query
            .push_bind(chat.value())
            .push(" AND album_id = ")
            .push_bind(album.value())
            .push(" ORDER BY number");

        self.fetch("find an album", query).await
    }

    async fn newest(&self, chat: ChatId) -> Result<Option<PostNumber>, StoreError> {
        let newest =
            sqlx::query_scalar::<_, Option<i32>>("SELECT max(number) FROM posts WHERE chat_id = ?")
                .bind(chat.value())
                .fetch_one(&self.pool)
                .await
                .map_err(|error| StoreError::new("find the newest post", &error.to_string()))?;

        Ok(newest.map(PostNumber::new))
    }

    async fn oldest(&self, chat: ChatId) -> Result<Option<PostNumber>, StoreError> {
        let oldest =
            sqlx::query_scalar::<_, Option<i32>>("SELECT min(number) FROM posts WHERE chat_id = ?")
                .bind(chat.value())
                .fetch_one(&self.pool)
                .await
                .map_err(|error| StoreError::new("find the oldest post", &error.to_string()))?;

        Ok(oldest.map(PostNumber::new))
    }

    async fn count(&self, chat: ChatId) -> Result<u64, StoreError> {
        let count = sqlx::query_scalar::<_, i64>("SELECT count(*) FROM posts WHERE chat_id = ?")
            .bind(chat.value())
            .fetch_one(&self.pool)
            .await
            .map_err(|error| StoreError::new("count posts", &error.to_string()))?;

        Ok(count.unsigned_abs())
    }

    async fn posted_since(&self, since: OffsetDateTime) -> Result<Vec<Post>, StoreError> {
        let mut query = QueryBuilder::new("SELECT * FROM posts WHERE posted_at >= ");
        query.push_bind(since.unix_timestamp()).push(" ORDER BY posted_at, chat_id, number");

        self.fetch("list recent posts", query).await
    }

    async fn search(&self, words: &str, limit: u32) -> Result<Vec<Post>, StoreError> {
        // each word quoted, so the operator's words are never read as the search's own syntax
        let quoted = words
            .split_whitespace()
            .map(|word| format!("\"{}\"", word.replace('"', "\"\"")))
            .collect::<Vec<_>>();

        if quoted.is_empty() {
            return Ok(Vec::new());
        }

        let mut query = QueryBuilder::new(
            "SELECT posts.* FROM posts_fts JOIN posts ON posts.row_id = posts_fts.rowid WHERE posts_fts MATCH ",
        );
        query
            .push_bind(quoted.join(" "))
            .push(" ORDER BY posts.posted_at DESC LIMIT ")
            .push_bind(limit);

        self.fetch("search posts", query).await
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;
    use crate::Database;

    fn post(number: i32, text: &str) -> Post {
        Post::new(
            PostId::new(ChatId::new(1), PostNumber::new(number)),
            datetime!(2026-12-13 10:00 UTC),
            Some(Sender::new(5, Some("John Doe".to_owned()))),
            text,
        )
    }

    #[tokio::test]
    async fn a_post_is_mirrored_whole_and_found_by_its_words_after_an_edit() {
        let folder = tempfile::tempdir().unwrap();
        let database = Database::open(&folder.path().join("telegram.db")).await.unwrap();
        let posts = database.posts();

        let original = post(20, "Продаю диван")
            .with_reply_to(PostNumber::new(3))
            .with_forwarded_from("Big shop")
            .with_media(MediaKind::Photo)
            .with_album(AlbumId::new(7));
        let edited = post(20, "Продаю стол").with_edited_at(datetime!(2026-12-13 12:00 UTC));

        posts.put_all(&[original.clone(), post(21, "Куплю диван")]).await.unwrap();

        let found = posts.find(original.id()).await.unwrap();

        assert_eq!(found, Some(original.clone()));

        posts.put_all(&[edited]).await.unwrap();

        let sofas = posts.search("диван", 10).await.unwrap();
        let tables = posts.search("стол", 10).await.unwrap();

        let numbers = |found: Vec<Post>| {
            found.iter().map(|post| post.id().number().value()).collect::<Vec<_>>()
        };

        assert_eq!(numbers(sofas), [21]);
        assert_eq!(numbers(tables), [20]);
        assert_eq!(
            posts.newest(ChatId::new(1)).await.unwrap(),
            Some(PostNumber::new(21))
        );
    }
}
