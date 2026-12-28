use dubizzle_domain::car::{Bounds, CarFilters, Choices, Figure, FilterError};
use dubizzle_domain::listing::Aed;
use dubizzle_domain::query::Query;
use dubizzle_domain::search::{Emirate, Search, Section};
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    year_min: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    year_max: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    km_min: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    km_max: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    specs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    transmissions: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    fuels: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sellers: Vec<String>,
    max_price_aed: Option<u64>,
    emirate: Option<String>,
}

impl StoredQuery {
    pub fn new(query: &Query) -> Self {
        let searches = query
            .searches()
            .iter()
            .map(|search| {
                let car = search.car();
                let owned = |names: Vec<&str>| names.into_iter().map(str::to_owned).collect();

                StoredSearch {
                    section: search.section().slug().to_owned(),
                    words: search.words().to_owned(),
                    bodies: owned(car.bodies().names()),
                    year_min: car.years().min().map(Figure::value),
                    year_max: car.years().max().map(Figure::value),
                    km_min: car.kilometres().min().map(Figure::value),
                    km_max: car.kilometres().max().map(Figure::value),
                    specs: owned(car.specs().names()),
                    transmissions: owned(car.transmissions().names()),
                    fuels: owned(car.fuels().names()),
                    sellers: owned(car.sellers().names()),
                    max_price_aed: search.max_price().map(Aed::value),
                    emirate: search.emirate().map(|emirate| emirate.slug().to_owned()),
                }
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

            let unread = |error: FilterError| format!("a search for {error}");
            let car = CarFilters::any()
                .with_bodies(Choices::named(&stored.bodies).map_err(unread)?)
                .with_years(Bounds::new(stored.year_min, stored.year_max).map_err(unread)?)
                .with_kilometres(Bounds::new(stored.km_min, stored.km_max).map_err(unread)?)
                .with_specs(Choices::named(&stored.specs).map_err(unread)?)
                .with_transmissions(Choices::named(&stored.transmissions).map_err(unread)?)
                .with_fuels(Choices::named(&stored.fuels).map_err(unread)?)
                .with_sellers(Choices::named(&stored.sellers).map_err(unread)?);

            let search = Search::new(
                section,
                &stored.words,
                stored.max_price_aed.map(Aed::new),
                emirate,
            );
            searches.push(search.with_car(car));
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
