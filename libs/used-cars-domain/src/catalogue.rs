use std::collections::BTreeMap;
use std::fmt;

use crate::ad::Ad;
use crate::market::Market;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct SlugError(String);

macro_rules! slug {
    ($name:ident, $what:literal) => {
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(String);

        impl $name {
            pub fn new(value: &str) -> Result<Self, SlugError> {
                let letters =
                    value.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');

                if value.is_empty() || !letters {
                    return Err(SlugError(format!("not the slug of a {}: {value}", $what)));
                }

                Ok(Self(value.to_owned()))
            }

            // "LAND CRUISER" is land-cruiser
            pub fn from_name(name: &str) -> Result<Self, SlugError> {
                let slug = name
                    .to_lowercase()
                    .split(|letter: char| !letter.is_ascii_alphanumeric())
                    .filter(|word| !word.is_empty())
                    .collect::<Vec<_>>()
                    .join("-");

                Self::new(&slug)
            }

            // "land-cruiser" is Land Cruiser, and "bmw" BMW: a word this short is mostly an acronym
            pub fn title(&self) -> String {
                self.0
                    .split('-')
                    .map(|word| match word.split_at_checked(1) {
                        Some((first, rest)) if word.len() > 3 => first.to_uppercase() + rest,
                        Some(_) | None => word.to_uppercase(),
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

slug!(CitySlug, "city");
slug!(MakeSlug, "make");
slug!(ModelSlug, "model");
slug!(BodySlug, "body");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Make {
    name: String,
    models: BTreeMap<ModelSlug, String>,
}

impl Make {
    pub fn new(name: String, models: BTreeMap<ModelSlug, String>) -> Self {
        Self { name, models }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn models(&self) -> &BTreeMap<ModelSlug, String> {
        &self.models
    }
}

// how much of what the market may ever sell its catalogue names
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coverage {
    // every make and model there is on it: one that isn't named can't be found
    Everything,
    // those in stock today: one that isn't named may come tomorrow
    InStock,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalogue {
    market: Market,
    coverage: Coverage,
    cities: BTreeMap<CitySlug, String>,
    makes: BTreeMap<MakeSlug, Make>,
    bodies: BTreeMap<BodySlug, String>,
}

impl Catalogue {
    pub fn new(
        market: Market,
        cities: BTreeMap<CitySlug, String>,
        makes: BTreeMap<MakeSlug, Make>,
        bodies: BTreeMap<BodySlug, String>,
    ) -> Self {
        Self {
            market,
            coverage: Coverage::Everything,
            cities,
            makes,
            bodies,
        }
    }

    pub fn from_stock(market: Market, ads: &[Ad]) -> Self {
        let mut cities = BTreeMap::new();
        let mut makes: BTreeMap<MakeSlug, Make> = BTreeMap::new();
        let mut bodies = BTreeMap::new();

        for ad in ads {
            makes
                .entry(ad.make().clone())
                .or_insert_with(|| Make::new(ad.make().title(), BTreeMap::new()))
                .models
                .insert(ad.model().clone(), ad.model().title());

            if let Some(city) = ad.city() {
                cities.insert(city.clone(), city.title());
            }

            if let Some(body) = ad.body() {
                bodies.insert(body.clone(), body.title());
            }
        }

        Self {
            market,
            coverage: Coverage::InStock,
            cities,
            makes,
            bodies,
        }
    }

    pub fn market(&self) -> Market {
        self.market
    }

    pub fn coverage(&self) -> Coverage {
        self.coverage
    }

    pub fn cities(&self) -> &BTreeMap<CitySlug, String> {
        &self.cities
    }

    pub fn makes(&self) -> &BTreeMap<MakeSlug, Make> {
        &self.makes
    }

    pub fn bodies(&self) -> &BTreeMap<BodySlug, String> {
        &self.bodies
    }

    pub fn city_name(&self, city: &CitySlug) -> Option<&str> {
        self.cities.get(city).map(String::as_str)
    }

    pub fn make_name(&self, make: &MakeSlug) -> Option<&str> {
        self.makes.get(make).map(Make::name)
    }

    pub fn model_name(&self, make: &MakeSlug, model: &ModelSlug) -> Option<&str> {
        self.makes.get(make).and_then(|make| make.models.get(model)).map(String::as_str)
    }

    pub fn body_name(&self, body: &BodySlug) -> Option<&str> {
        self.bodies.get(body).map(String::as_str)
    }

    pub fn lists_city(&self, city: &CitySlug) -> bool {
        self.cities.contains_key(city)
    }

    pub fn lists_make(&self, make: &MakeSlug) -> bool {
        self.makes.contains_key(make)
    }

    pub fn lists_model(&self, make: &MakeSlug, model: &ModelSlug) -> bool {
        self.makes.get(make).is_some_and(|make| make.models.contains_key(model))
    }

    pub fn lists_body(&self, body: &BodySlug) -> bool {
        self.bodies.contains_key(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_are_what_carswitch_can_name() {
        assert!(CitySlug::new("abudhabi").is_ok());
        assert!(ModelSlug::new("3-series").is_ok());
        assert!(MakeSlug::new("").is_err());
        assert!(MakeSlug::new("Mercedes Benz").is_err());
        assert!(BodySlug::new("SUV").is_err());
    }

    #[test]
    fn a_slug_error_says_what_it_was() {
        let error = MakeSlug::new("Toyota").unwrap_err();

        assert_eq!(error.to_string(), "not the slug of a make: Toyota");
    }
}
