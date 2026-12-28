use std::collections::BTreeMap;

use async_trait::async_trait;
use counterparty_domain::fingerprint::Fingerprint;
use futures_util::future::join_all;
use tracing::warn;

// a photo as its place gave it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Photo {
    media_type: String,
    bytes: Vec<u8>,
}

impl Photo {
    pub fn new(media_type: &str, bytes: Vec<u8>) -> Self {
        Self {
            media_type: media_type.to_owned(),
            bytes,
        }
    }

    pub fn media_type(&self) -> &str {
        &self.media_type
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct PhotoUnread {
    reason: String,
}

impl PhotoUnread {
    pub fn new(reason: &str) -> Self {
        Self {
            reason: reason.to_owned(),
        }
    }
}

// where a thing's photos are read from. It keeps its own pace: all of a thing's photos are asked for together
#[async_trait]
pub trait PhotoSource: Send + Sync {
    async fn photo(&self, url: &str) -> Result<Photo, PhotoUnread>;
}

// a photo on its way to an order: its bytes, or none for one the broker has from before
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentPhoto {
    media_type: String,
    bytes: Option<Vec<u8>>,
    fingerprint: Option<Fingerprint>,
}

impl SentPhoto {
    pub fn media_type(&self) -> &str {
        &self.media_type
    }

    pub fn bytes(&self) -> Option<&[u8]> {
        self.bytes.as_deref()
    }

    pub fn fingerprint(&self) -> Option<&Fingerprint> {
        self.fingerprint.as_ref()
    }
}

// the photos of a thing found, in its place's order
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Photos {
    sent: Vec<SentPhoto>,
    is_whole: bool,
}

impl Photos {
    // photos that have no address to be known by the next time
    pub fn new(photos: Vec<Photo>) -> Self {
        let sent = photos
            .into_iter()
            .map(|photo| SentPhoto {
                media_type: photo.media_type,
                bytes: Some(photo.bytes),
                fingerprint: None,
            })
            .collect();

        Self {
            sent,
            is_whole: true,
        }
    }

    // a photo the broker has, by its media types, isn't read again. One that can't be read is left out, as a thing is
    // worth telling without it. A place gives a photo that changed another address, so its address is what it is known by
    pub async fn read(
        urls: &[&str],
        had: &BTreeMap<Fingerprint, String>,
        source: &dyn PhotoSource,
    ) -> Self {
        let read = join_all(urls.iter().map(async |url| {
            let fingerprint = Fingerprint::photo(url);

            if let Some(media_type) = had.get(&fingerprint) {
                return Ok(SentPhoto {
                    media_type: media_type.clone(),
                    bytes: None,
                    fingerprint: Some(fingerprint),
                });
            }

            let photo = source.photo(url).await?;

            Ok::<_, PhotoUnread>(SentPhoto {
                media_type: photo.media_type,
                bytes: Some(photo.bytes),
                fingerprint: Some(fingerprint),
            })
        }))
        .await;

        let mut sent = Vec::new();
        for (url, photo) in urls.iter().zip(read) {
            match photo {
                Ok(photo) => sent.push(photo),
                Err(error) => {
                    warn!(%error, url, "a photo can't be read, so what it shows goes without it");
                }
            }
        }

        Self {
            is_whole: sent.len() == urls.len(),
            sent,
        }
    }

    pub fn sent(&self) -> &[SentPhoto] {
        &self.sent
    }

    // none of them is missing
    pub fn is_whole(&self) -> bool {
        self.is_whole
    }
}
