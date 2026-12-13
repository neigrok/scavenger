use async_trait::async_trait;
use sqlx::SqlitePool;
use telegram_actions::repositories::{AdRepository, StoreError};
use telegram_domain::ad::{Ad, AdKind};
use telegram_domain::chat::ChatId;
use telegram_domain::post::{PostId, PostNumber};
use telegram_domain::reading::AdReading;
use time::OffsetDateTime;

use crate::json::ItemJson;

pub struct AdStore {
    pool: SqlitePool,
}

#[derive(sqlx::FromRow)]
struct AdRow {
    chat_id: i64,
    number: i32,
    posted_at: i64,
    revision: i64,
    kind: String,
    items: String,
    record: String,
}

impl AdRow {
    fn into_ad(self) -> Result<Ad, StoreError> {
        let doing = format!("read the ad of post {}/{}", self.chat_id, self.number);
        let unreadable = |reason: String| StoreError::new(&doing, &reason);
        let moment = |seconds: i64| {
            OffsetDateTime::from_unix_timestamp(seconds)
                .map_err(|error| unreadable(error.to_string()))
        };

        let kind = AdKind::named(&self.kind)
            .ok_or_else(|| unreadable(format!("a kind of \"{}\"", self.kind)))?;
        let items = serde_json::from_str::<Vec<ItemJson>>(&self.items)
            .map_err(|error| unreadable(error.to_string()))?;

        let read = items.into_iter().map(ItemJson::into_item).collect::<Result<Vec<_>, _>>()?;

        let id = PostId::new(ChatId::new(self.chat_id), PostNumber::new(self.number));
        let reading = AdReading::new(id, kind, read, &self.record);

        Ok(Ad::kept(
            reading,
            moment(self.posted_at)?,
            moment(self.revision)?,
        ))
    }
}

impl AdStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl AdRepository for AdStore {
    async fn put_all(&self, ads: &[Ad]) -> Result<(), StoreError> {
        let failed = |reason: String| StoreError::new("put ads", &reason);
        let mut transaction = self.pool.begin().await.map_err(|error| failed(error.to_string()))?;

        for ad in ads {
            let items = ad.items().iter().map(ItemJson::from).collect::<Vec<_>>();
            let items = serde_json::to_string(&items).map_err(|error| failed(error.to_string()))?;

            sqlx::query(
                "INSERT INTO ads (chat_id, number, posted_at, revision, kind, items, record) \
                 VALUES (?, ?, ?, ?, ?, ?, ?) \
                 ON CONFLICT (chat_id, number) DO UPDATE SET posted_at = excluded.posted_at, \
                 revision = excluded.revision, kind = excluded.kind, items = excluded.items, \
                 record = excluded.record",
            )
            .bind(ad.post().chat().value())
            .bind(ad.post().number().value())
            .bind(ad.posted_at().unix_timestamp())
            .bind(ad.revision().unix_timestamp())
            .bind(ad.kind().name())
            .bind(items)
            .bind(ad.record())
            .execute(&mut *transaction)
            .await
            .map_err(|error| failed(error.to_string()))?;
        }

        transaction.commit().await.map_err(|error| failed(error.to_string()))?;

        Ok(())
    }

    async fn find(&self, post: PostId) -> Result<Option<Ad>, StoreError> {
        let row = sqlx::query_as::<_, AdRow>("SELECT * FROM ads WHERE chat_id = ? AND number = ?")
            .bind(post.chat().value())
            .bind(post.number().value())
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| StoreError::new("find an ad", &error.to_string()))?;

        row.map(AdRow::into_ad).transpose()
    }

    async fn posted_since(&self, since: OffsetDateTime) -> Result<Vec<Ad>, StoreError> {
        let rows =
            sqlx::query_as::<_, AdRow>("SELECT * FROM ads WHERE posted_at >= ? ORDER BY posted_at")
                .bind(since.unix_timestamp())
                .fetch_all(&self.pool)
                .await
                .map_err(|error| StoreError::new("list recent ads", &error.to_string()))?;

        rows.into_iter().map(AdRow::into_ad).collect()
    }
}

#[cfg(test)]
mod tests {
    use telegram_domain::ad::Item;
    use telegram_domain::category::Category;
    use telegram_domain::money::{Currency, Price};
    use telegram_domain::post::Post;
    use time::macros::datetime;

    use super::*;
    use crate::Database;

    #[tokio::test]
    async fn an_ad_is_kept_with_its_items_and_replaced_by_a_newer_reading() {
        let folder = tempfile::tempdir().unwrap();
        let database = Database::open(&folder.path().join("telegram.db")).await.unwrap();
        let ads = database.ads();

        let post = Post::new(
            PostId::new(ChatId::new(1), PostNumber::new(20)),
            datetime!(2026-12-13 10:00 UTC),
            None,
            "Big sofa, 500 AED",
        );
        let edited = post.clone().with_edited_at(datetime!(2026-12-13 12:00 UTC));
        let sofa = Item::new(
            "Big sofa",
            Category::Furniture,
            vec!["sofa".to_owned()],
            Some(Price::new(500, Currency::new("AED").unwrap())),
        );

        let read = Ad::new(
            &post,
            AdReading::new(
                post.id(),
                AdKind::Sale,
                vec![sofa.clone()],
                r#"{"kind":"sale"}"#,
            ),
        );
        let read_again = Ad::new(
            &edited,
            AdReading::new(post.id(), AdKind::Sale, vec![sofa], "{}"),
        );

        ads.put_all(std::slice::from_ref(&read)).await.unwrap();

        assert_eq!(ads.find(post.id()).await.unwrap(), Some(read));

        ads.put_all(std::slice::from_ref(&read_again)).await.unwrap();

        assert_eq!(
            ads.posted_since(datetime!(2026-12-01 0:00 UTC)).await.unwrap(),
            [read_again]
        );
    }
}
