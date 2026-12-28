use std::time::Duration;

use async_trait::async_trait;
use counterparty::taking::photos::{Photo, PhotoSource, PhotoUnread};
use web::client::{Client, Files};
use web::limiter::Limiter;

// photos come from an image host of their own, which no page waits for and which needs no pause between them
const AT_ONCE: usize = 8;

// a site's photos, read from their addresses
pub struct WebPhotos {
    limiter: Limiter<()>,
    files: Box<dyn Files>,
}

impl WebPhotos {
    pub fn new() -> Self {
        Self {
            limiter: Limiter::new(AT_ONCE, Duration::ZERO),
            files: Box::new(Client::new(Duration::from_secs(30))),
        }
    }
}

impl Default for WebPhotos {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl PhotoSource for WebPhotos {
    async fn photo(&self, url: &str) -> Result<Photo, PhotoUnread> {
        let _turn = self.limiter.turn(()).await;
        let image =
            self.files.fetch(url).await.map_err(|error| PhotoUnread::new(&error.to_string()))?;

        Ok(Photo::new(image.media_type(), image.bytes().to_vec()))
    }
}
