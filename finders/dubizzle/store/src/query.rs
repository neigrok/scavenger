use dubizzle_domain::listing::Aed;
use dubizzle_domain::query::Query;
use dubizzle_domain::search::{Emirate, Search, Section};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

// a query as the answers table keeps it, in the slugs the reader speaks
#[derive(Serialize, Deserialize)]
pub struct StoredQuery {
    searches: Vec<StoredSearch>,
    #[serde(with = "time::serde::rfc3339")]
    hot_until: OffsetDateTime,
}

#[derive(Serialize, Deserialize)]
struct StoredSearch {
    section: String,
    words: String,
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
                max_price_aed: search.max_price().map(Aed::value),
                emirate: search.emirate().map(|emirate| emirate.slug().to_owned()),
            })
            .collect();

        Self {
            searches,
            hot_until: query.hot_until(),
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

            searches.push(Search::new(
                section,
                &stored.words,
                stored.max_price_aed.map(Aed::new),
                emirate,
            ));
        }

        Ok(Query::new(searches, self.hot_until))
    }
}
