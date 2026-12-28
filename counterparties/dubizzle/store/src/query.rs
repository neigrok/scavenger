use dubizzle_domain::query::Query;
use dubizzle_json::{SearchError, SearchJson};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

// a query as the answers table keeps it. A market's is told once, so it is never hot, and it keeps what it can't check
// instead
#[derive(Serialize, Deserialize)]
pub struct StoredQuery {
    searches: Vec<SearchJson>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    hot_until: Option<OffsetDateTime>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    not_checked: Vec<String>,
}

impl StoredQuery {
    pub fn new(query: &Query) -> Self {
        let searches = query.searches().iter().map(SearchJson::from).collect();

        match query {
            Query::Listings { hot_until, .. } => Self {
                searches,
                hot_until: Some(*hot_until),
                not_checked: Vec::new(),
            },
            Query::Market { not_checked, .. } => Self {
                searches,
                hot_until: None,
                not_checked: not_checked.clone(),
            },
        }
    }

    pub fn into_query(self) -> Result<Query, SearchError> {
        let searches = self.searches.into_iter().map(SearchJson::into_search);
        let searches = searches.collect::<Result<Vec<_>, _>>()?;

        match self.hot_until {
            Some(hot_until) => Ok(Query::Listings {
                searches,
                hot_until,
            }),
            None => Ok(Query::Market {
                searches,
                not_checked: self.not_checked,
            }),
        }
    }
}
