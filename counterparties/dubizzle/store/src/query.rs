use std::collections::BTreeSet;

use dubizzle_domain::listing::Aed;
use dubizzle_domain::query::Query;
use dubizzle_domain::search::{Body, Emirate, Search, Section};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

// a query as the answers table keeps it, in the slugs the reader speaks. A market's is told once, so it is never hot,
// and it keeps what it can't check instead
#[derive(Serialize, Deserialize)]
pub struct StoredQuery {
    searches: Vec<StoredSearch>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    hot_until: Option<OffsetDateTime>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    not_checked: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct StoredSearch {
    section: String,
    words: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    bodies: Vec<String>,
    max_price_aed: Option<u64>,
    emirate: Option<String>,
}

impl StoredQuery {
    pub fn new(query: &Query) -> Self {
        let searches = query
            .searches()
            .iter()
            .map(|search| StoredSearch {
                section: search.section().slug().to_owned(),
                words: search.words().to_owned(),
                bodies: search.bodies().iter().map(|body| body.name().to_owned()).collect(),
                max_price_aed: search.max_price().map(Aed::value),
                emirate: search.emirate().map(|emirate| emirate.slug().to_owned()),
            })
            .collect();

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

    pub fn into_query(self) -> Result<Query, String> {
        let mut searches = Vec::new();

        for stored in self.searches {
            let Some(section) = Section::parse(&stored.section) else {
                return Err(format!("a search in the section \"{}\"", stored.section));
            };

            let emirate = match stored.emirate {
                Some(slug) => match Emirate::parse(&slug) {
                    Some(emirate) => Some(emirate),
                    None => return Err(format!("a search in the emirate \"{slug}\"")),
                },
                None => None,
            };

            let bodies = stored.bodies.iter().map(|name| {
                Body::parse(name).ok_or_else(|| format!("a search for a body of \"{name}\""))
            });
            let bodies = bodies.collect::<Result<BTreeSet<_>, _>>()?;

            let search = Search::new(
                section,
                &stored.words,
                stored.max_price_aed.map(Aed::new),
                emirate,
            );
            searches.push(search.with_bodies(bodies));
        }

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
