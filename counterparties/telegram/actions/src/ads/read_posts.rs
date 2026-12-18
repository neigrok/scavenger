use std::cmp::Reverse;

use telegram_domain::ad::{Ad, Readings};
use telegram_domain::reading::AdReading;
use time::OffsetDateTime;

use crate::reader::{AdReader, ReaderError};
use crate::repositories::{AdRepository, PostRepository, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum ReadPostsError {
    #[error(transparent)]
    Reader(#[from] ReaderError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// reads one batch of the posts within reach whose latest revision isn't read yet, newest first: what was just posted
// is read at once, however far back the reading still has to go
pub struct ReadPosts<'a> {
    posts: &'a dyn PostRepository,
    ads: &'a dyn AdRepository,
    reader: &'a dyn AdReader,
}

impl<'a> ReadPosts<'a> {
    pub fn new(
        posts: &'a dyn PostRepository,
        ads: &'a dyn AdRepository,
        reader: &'a dyn AdReader,
    ) -> Self {
        Self { posts, ads, reader }
    }

    pub async fn run(
        &self,
        since: OffsetDateTime,
        batch: usize,
    ) -> Result<Vec<Ad>, ReadPostsError> {
        let posts = self.posts.posted_since(since).await?;
        let ads = self.ads.posted_since(since).await?;

        let readings = Readings::new(&ads);
        let mut unread = posts
            .into_iter()
            .filter(|post| post.readable_since(since) && readings.lack(post))
            .collect::<Vec<_>>();

        unread.sort_by_key(|post| Reverse((post.posted_at(), post.id())));
        unread.truncate(batch);

        if unread.is_empty() {
            return Ok(Vec::new());
        }

        let read = self.reader.read(&unread).await?;

        let ads = unread
            .iter()
            .map(|post| {
                let reading = read.iter().find(|reading| reading.post() == post.id());
                let reading = reading.cloned().unwrap_or_else(|| AdReading::silent(post.id()));

                Ad::new(post, reading)
            })
            .collect::<Vec<_>>();

        self.ads.put_all(&ads).await?;

        Ok(ads)
    }
}

#[cfg(test)]
mod tests {
    use telegram_domain::ad::AdKind;
    use time::macros::datetime;

    use super::*;
    use crate::testing::{FakeAds, FakePosts, ScriptedAdReader, post};

    #[tokio::test]
    async fn a_post_is_read_once_per_revision_newest_first_and_one_the_reader_skips_is_not_read_again()
     {
        let posts = FakePosts::new();
        let ads = FakeAds::new();
        let reader = ScriptedAdReader::selling_only(&[post(1, 20).id()]);
        let since = datetime!(2026-12-01 0:00 UTC);

        posts.put_all(&[post(1, 20), post(1, 21)]).await.unwrap();

        let action = ReadPosts::new(&posts, &ads, &reader);

        let first = action.run(since, 25).await.unwrap();
        let again = action.run(since, 25).await.unwrap();

        let read =
            first.iter().map(|ad| (ad.post().number().value(), ad.kind())).collect::<Vec<_>>();

        assert_eq!(read, [(21, AdKind::Other), (20, AdKind::Sale)]);
        assert!(again.is_empty());

        posts
            .put_all(&[post(1, 21).with_edited_at(datetime!(2026-12-13 12:00 UTC))])
            .await
            .unwrap();

        let edited = action.run(since, 25).await.unwrap();

        assert_eq!(edited.len(), 1);
        assert_eq!(*reader.batches.lock().await, [2, 1]);
    }
}
