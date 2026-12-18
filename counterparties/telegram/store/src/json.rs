use serde::{Deserialize, Serialize};
use telegram_actions::repositories::StoreError;
use telegram_domain::ad::Item;
use telegram_domain::category::Category;
use telegram_domain::money::{Currency, Price};
use telegram_domain::query::{Asked, Phrase, Query};

// the shapes kept as JSON in a column: an ad's items, what a yes was asked

#[derive(Serialize, Deserialize)]
pub struct PriceJson {
    amount: u64,
    currency: String,
}

impl From<&Price> for PriceJson {
    fn from(price: &Price) -> Self {
        Self {
            amount: price.amount(),
            currency: price.currency().code().to_owned(),
        }
    }
}

impl PriceJson {
    pub fn into_price(self) -> Result<Price, StoreError> {
        let currency = Currency::new(&self.currency)
            .map_err(|error| StoreError::new("read a price", &error.to_string()))?;

        Ok(Price::new(self.amount, currency))
    }
}

#[derive(Serialize, Deserialize)]
pub struct ItemJson {
    title: String,
    category: String,
    words: Vec<String>,
    price: Option<PriceJson>,
}

impl From<&Item> for ItemJson {
    fn from(item: &Item) -> Self {
        Self {
            title: item.title().to_owned(),
            category: item.category().slug().to_owned(),
            words: item.words().to_vec(),
            price: item.price().map(PriceJson::from),
        }
    }
}

impl ItemJson {
    pub fn into_item(self) -> Result<Item, StoreError> {
        let category = Category::with_slug(&self.category).ok_or_else(|| {
            StoreError::new(
                "read an item",
                &format!("a category of \"{}\"", self.category),
            )
        })?;
        let price = self.price.map(PriceJson::into_price).transpose()?;

        Ok(Item::new(&self.title, category, self.words, price))
    }
}

#[derive(Serialize, Deserialize)]
pub struct QueryJson {
    categories: Vec<String>,
    phrases: Vec<String>,
    max_price: Option<PriceJson>,
}

impl From<&Query> for QueryJson {
    fn from(query: &Query) -> Self {
        Self {
            categories: query
                .categories()
                .iter()
                .map(|category| category.slug().to_owned())
                .collect(),
            phrases: query.phrases().iter().map(Phrase::text).collect(),
            max_price: query.max_price().map(PriceJson::from),
        }
    }
}

// a yes for posts is its query; a market's has what the posts can't be checked for beside it. One kept before markets
// were told is for posts
#[derive(Serialize, Deserialize)]
pub struct AskedJson {
    #[serde(flatten)]
    query: QueryJson,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    market: Option<MarketJson>,
}

#[derive(Serialize, Deserialize)]
pub struct MarketJson {
    not_checked: Vec<String>,
}

impl From<&Asked> for AskedJson {
    fn from(asked: &Asked) -> Self {
        match asked {
            Asked::Posts(query) => Self {
                query: QueryJson::from(query),
                market: None,
            },
            Asked::Market { query, not_checked } => Self {
                query: QueryJson::from(query),
                market: Some(MarketJson {
                    not_checked: not_checked.clone(),
                }),
            },
        }
    }
}

impl AskedJson {
    pub fn into_asked(self) -> Result<Asked, StoreError> {
        let query = self.query.into_query()?;

        match self.market {
            None => Ok(Asked::Posts(query)),
            Some(market) => Ok(Asked::Market {
                query,
                not_checked: market.not_checked,
            }),
        }
    }
}

impl QueryJson {
    pub fn into_query(self) -> Result<Query, StoreError> {
        let mut categories = std::collections::BTreeSet::new();

        for slug in &self.categories {
            let category = Category::with_slug(slug).ok_or_else(|| {
                StoreError::new("read a query", &format!("a category of \"{slug}\""))
            })?;

            categories.insert(category);
        }

        let phrases = self.phrases.iter().map(|phrase| Phrase::new(phrase)).collect();
        let max_price = self.max_price.map(PriceJson::into_price).transpose()?;

        Ok(Query::new(categories, phrases, max_price))
    }
}
