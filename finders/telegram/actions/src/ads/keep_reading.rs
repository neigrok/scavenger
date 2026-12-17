use std::time::Duration;

use time::OffsetDateTime;
use tokio::sync::watch;
use tracing::{info, warn};

use crate::ads::read_posts::ReadPosts;
use crate::reader::AdReader;
use crate::repositories::{AdRepository, PostRepository};

// posts are read in batches this big: one call to the model each
const BATCH: usize = 25;
// posts written within this long of each other share a batch
const EVERY: Duration = Duration::from_secs(20);

// reads the posts as they are mirrored, and tells whoever listens once there are new ads
pub struct KeepReading<'a> {
    posts: &'a dyn PostRepository,
    ads: &'a dyn AdRepository,
    reader: &'a dyn AdReader,
    horizon: time::Duration,
    news: &'a watch::Sender<()>,
}

impl<'a> KeepReading<'a> {
    pub fn new(
        posts: &'a dyn PostRepository,
        ads: &'a dyn AdRepository,
        reader: &'a dyn AdReader,
        horizon: time::Duration,
        news: &'a watch::Sender<()>,
    ) -> Self {
        Self {
            posts,
            ads,
            reader,
            horizon,
            news,
        }
    }

    // never ends
    pub async fn run(&self) {
        loop {
            let since = OffsetDateTime::now_utc() - self.horizon;

            match ReadPosts::new(self.posts, self.ads, self.reader).run(since, BATCH).await {
                // more may be waiting than one batch holds
                Ok(fresh) if !fresh.is_empty() => {
                    info!(ads = fresh.len(), "read posts");
                    self.news.send_replace(());
                    continue;
                }
                Ok(_) => {}
                Err(error) => warn!(%error, "the posts can't be read"),
            }

            tokio::time::sleep(EVERY).await;
        }
    }
}
