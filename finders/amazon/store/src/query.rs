use amazon_domain::price::{Aed, PriceError};
use amazon_domain::search::{Query, Search};
use serde::{Deserialize, Serialize};

// a query as the answers table keeps it
#[derive(Serialize, Deserialize)]
pub struct StoredQuery {
    searches: Vec<StoredSearch>,
}

#[derive(Serialize, Deserialize)]
struct StoredSearch {
    words: String,
    max_price_aed: Option<String>,
}

impl StoredQuery {
    pub fn new(query: &Query) -> Self {
        let searches = query
            .searches()
            .iter()
            .map(|search| StoredSearch {
                words: search.words().to_owned(),
                max_price_aed: search.max_price().map(Aed::amount),
            })
            .collect();

        Self { searches }
    }

    pub fn into_query(self) -> Result<Query, PriceError> {
        let mut searches = Vec::new();

        for stored in self.searches {
            let max_price =
                stored.max_price_aed.map(|amount| Aed::parse(&amount, "AED")).transpose()?;

            searches.push(Search::new(&stored.words, max_price));
        }

        Ok(Query::new(searches))
    }
}
