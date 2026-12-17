use std::sync::{Mutex, MutexGuard, PoisonError};

use carswitch_domain::ad::ListingId;
use carswitch_domain::index::{Index, Refresh};
use time::OffsetDateTime;
use tokio::sync::watch;

// what carswitch.com sells, as last read: kept up by one loop, and looked through by every order on its own. It tells
// whoever listens when an ad was added or changed
pub struct SharedIndex {
    index: Mutex<Index>,
    news: watch::Sender<()>,
}

impl Default for SharedIndex {
    fn default() -> Self {
        Self {
            index: Mutex::new(Index::new()),
            news: watch::Sender::new(()),
        }
    }
}

impl SharedIndex {
    pub fn new() -> Self {
        Self::default()
    }

    // the index as it is now, for reading at leisure while others go on changing it
    pub fn snapshot(&self) -> Index {
        self.index().clone()
    }

    // hears of every change after this call
    pub fn news(&self) -> watch::Receiver<()> {
        self.news.subscribe()
    }

    pub fn apply(&self, refresh: Refresh<'_>, now: OffsetDateTime) {
        let changed = self.index().apply(refresh, now);

        // an ad that is gone is news to nobody
        if !changed.added().is_empty() || !changed.changed().is_empty() {
            self.news.send_replace(());
        }
    }

    pub fn delivered(&self, listing: ListingId, at: OffsetDateTime) {
        self.index().delivered(listing, at);
    }

    // every change is one call on the index, so one who panicked holding it left it whole
    fn index(&self) -> MutexGuard<'_, Index> {
        self.index.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
