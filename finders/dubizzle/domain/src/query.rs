use time::{Duration, OffsetDateTime};

use crate::search::Search;

// an order's searches stay hot for two days after it is published: by then the seeker has what Dubizzle
// had for it and what was posted since, and the searches are dropped
pub const HOT_FOR: Duration = Duration::days(2);

// what an order answered yes is looked for with on Dubizzle
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Query {
    // the listings its searches bring, each as it comes, until they go cold
    Listings {
        searches: Vec<Search>,
        hot_until: OffsetDateTime,
    },
    // what everything its searches list is offered for, told once, and what of the order they can't check
    Market {
        searches: Vec<Search>,
        not_checked: Vec<String>,
    },
}

impl Query {
    pub fn searches(&self) -> &[Search] {
        match self {
            Query::Listings { searches, .. } | Query::Market { searches, .. } => searches,
        }
    }
}
