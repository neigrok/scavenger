use time::{Duration, OffsetDateTime};

use crate::search::Search;

// an order's searches stay hot for two days after it is published: by then the seeker has what Dubizzle
// had for it and what was posted since, and the searches are dropped
pub const HOT_FOR: Duration = Duration::days(2);

// what an order answered yes is looked for with on Dubizzle, and until when
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    searches: Vec<Search>,
    hot_until: OffsetDateTime,
}

impl Query {
    pub fn new(searches: Vec<Search>, hot_until: OffsetDateTime) -> Self {
        Self {
            searches,
            hot_until,
        }
    }

    pub fn searches(&self) -> &[Search] {
        &self.searches
    }

    pub fn hot_until(&self) -> OffsetDateTime {
        self.hot_until
    }

    pub fn is_hot(&self, now: OffsetDateTime) -> bool {
        now < self.hot_until
    }
}
