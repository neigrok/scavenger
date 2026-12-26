use std::time::Duration;

use time::OffsetDateTime;
use tokio::time::{Instant, interval_at};
use tracing::{info, warn};
use used_cars_domain::index::Refresh;

use crate::index::SharedIndex;
use crate::site::{SiteError, Stock};

// keeps the index true to a site that is read whole each time
pub struct KeepStock<'a> {
    site: &'a dyn Stock,
    index: &'a SharedIndex,
}

impl<'a> KeepStock<'a> {
    pub fn new(site: &'a dyn Stock, index: &'a SharedIndex) -> Self {
        Self { site, index }
    }

    pub async fn walk(&self) -> Result<(), SiteError> {
        let ads = self.site.ads().await?;

        self.index.apply(Refresh::Walked(&ads), OffsetDateTime::now_utc());

        info!(ads = ads.len(), "walked");

        Ok(())
    }

    // goes on from an index that was walked, and never ends
    pub async fn run(&self, every: Duration) {
        let mut walk = interval_at(Instant::now() + every, every);

        loop {
            walk.tick().await;

            // the index stands as it was until a walk reads the site whole
            if let Err(error) = self.walk().await {
                warn!(%error, "the walk failed");
            }
        }
    }
}
