use std::collections::BTreeSet;
use std::fmt;

use crate::listing::Grouped;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FilterError {
    #[error("a car's {kind} of \"{name}\", which Dubizzle doesn't list")]
    Unlisted { kind: &'static str, name: String },
    #[error("a car's {kind} from {min} to {max}, which nothing fits")]
    Crossed {
        kind: &'static str,
        min: u32,
        max: u32,
    },
}

// what a seller picks from one of Dubizzle's lists, and seldom writes
pub trait Choice: Copy + Ord + 'static {
    const KIND: &'static str;

    fn all() -> &'static [Self];

    // as Dubizzle lists it
    fn name(self) -> &'static str;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Body {
    Sedan,
    Hatchback,
    Suv,
    Crossover,
    Coupe,
    SportsCar,
    Wagon,
    Van,
    PickUpTruck,
    SoftTopConvertible,
    HardTopConvertible,
}

impl Choice for Body {
    const KIND: &'static str = "body";

    fn all() -> &'static [Self] {
        &[
            Body::Sedan,
            Body::Hatchback,
            Body::Suv,
            Body::Crossover,
            Body::Coupe,
            Body::SportsCar,
            Body::Wagon,
            Body::Van,
            Body::PickUpTruck,
            Body::SoftTopConvertible,
            Body::HardTopConvertible,
        ]
    }

    fn name(self) -> &'static str {
        match self {
            Body::Sedan => "Sedan",
            Body::Hatchback => "Hatchback",
            Body::Suv => "SUV",
            Body::Crossover => "Crossover",
            Body::Coupe => "Coupe",
            Body::SportsCar => "Sports Car",
            Body::Wagon => "Wagon",
            Body::Van => "Van",
            Body::PickUpTruck => "Pick Up Truck",
            Body::SoftTopConvertible => "Soft Top Convertible",
            Body::HardTopConvertible => "Hard Top Convertible",
        }
    }
}

// the market a car was built for
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Specs {
    Gcc,
    American,
    European,
    Chinese,
    Japanese,
    Korean,
    Canadian,
    Other,
}

impl Choice for Specs {
    const KIND: &'static str = "specs";

    fn all() -> &'static [Self] {
        &[
            Specs::Gcc,
            Specs::American,
            Specs::European,
            Specs::Chinese,
            Specs::Japanese,
            Specs::Korean,
            Specs::Canadian,
            Specs::Other,
        ]
    }

    fn name(self) -> &'static str {
        match self {
            Specs::Gcc => "GCC Specs",
            Specs::American => "American Specs",
            Specs::European => "European Specs",
            Specs::Chinese => "Chinese Specs",
            Specs::Japanese => "Japanese Specs",
            Specs::Korean => "Korean Specs",
            Specs::Canadian => "Canadian Specs",
            Specs::Other => "Other",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Transmission {
    Automatic,
    Manual,
}

impl Choice for Transmission {
    const KIND: &'static str = "transmission";

    fn all() -> &'static [Self] {
        &[Transmission::Automatic, Transmission::Manual]
    }

    fn name(self) -> &'static str {
        match self {
            Transmission::Automatic => "Automatic Transmission",
            Transmission::Manual => "Manual Transmission",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Fuel {
    Petrol,
    Diesel,
    Hybrid,
    PlugInHybrid,
    Electric,
}

impl Choice for Fuel {
    const KIND: &'static str = "fuel";

    fn all() -> &'static [Self] {
        &[
            Fuel::Petrol,
            Fuel::Diesel,
            Fuel::Hybrid,
            Fuel::PlugInHybrid,
            Fuel::Electric,
        ]
    }

    fn name(self) -> &'static str {
        match self {
            Fuel::Petrol => "Petrol",
            Fuel::Diesel => "Diesel",
            Fuel::Hybrid => "Hybrid",
            Fuel::PlugInHybrid => "Plug-in Hybrid",
            Fuel::Electric => "Electric",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Seller {
    Owner,
    // a dealership's certified cars are a dealer's too
    Dealer,
}

impl Choice for Seller {
    const KIND: &'static str = "seller";

    fn all() -> &'static [Self] {
        &[Seller::Owner, Seller::Dealer]
    }

    fn name(self) -> &'static str {
        match self {
            Seller::Owner => "Owner",
            Seller::Dealer => "Dealer",
        }
    }
}

// those of one list that will do; none when any will
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Choices<T: Choice> {
    chosen: BTreeSet<T>,
}

impl<T: Choice> Choices<T> {
    pub fn new(chosen: &[T]) -> Self {
        Self {
            chosen: chosen.iter().copied().collect(),
        }
    }

    pub fn named(names: &[String]) -> Result<Self, FilterError> {
        let chosen = names.iter().map(|name| {
            let listed = T::all().iter().copied().find(|choice| choice.name() == name);

            listed.ok_or_else(|| FilterError::Unlisted {
                kind: T::KIND,
                name: name.clone(),
            })
        });

        Ok(Self {
            chosen: chosen.collect::<Result<_, _>>()?,
        })
    }

    pub fn is_any(&self) -> bool {
        self.chosen.is_empty()
    }

    pub fn chosen(&self) -> &BTreeSet<T> {
        &self.chosen
    }

    pub fn names(&self) -> Vec<&'static str> {
        self.chosen.iter().map(|choice| choice.name()).collect()
    }

    // Sedan or Hatchback
    pub fn describe(&self) -> Option<String> {
        (!self.is_any()).then(|| self.names().join(" or "))
    }
}

// a number a car has, by which Dubizzle filters
pub trait Figure: Copy + Ord + fmt::Display {
    const KIND: &'static str;

    fn new(value: u32) -> Self;

    fn value(self) -> u32;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Year(u32);

impl Figure for Year {
    const KIND: &'static str = "year";

    fn new(value: u32) -> Self {
        Self(value)
    }

    fn value(self) -> u32 {
        self.0
    }
}

impl fmt::Display for Year {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Kilometres(u32);

impl Figure for Kilometres {
    const KIND: &'static str = "kilometres";

    fn new(value: u32) -> Self {
        Self(value)
    }

    fn value(self) -> u32 {
        self.0
    }
}

// 90,000 km
impl fmt::Display for Kilometres {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} km", Grouped::new(u64::from(self.0)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Bounds<T: Figure> {
    min: Option<T>,
    max: Option<T>,
}

impl<T: Figure> Bounds<T> {
    pub fn new(min: Option<u32>, max: Option<u32>) -> Result<Self, FilterError> {
        if let (Some(min), Some(max)) = (min, max)
            && min > max
        {
            return Err(FilterError::Crossed {
                kind: T::KIND,
                min,
                max,
            });
        }

        Ok(Self {
            min: min.map(T::new),
            max: max.map(T::new),
        })
    }

    pub fn any() -> Self {
        Self {
            min: None,
            max: None,
        }
    }

    pub fn min(&self) -> Option<T> {
        self.min
    }

    pub fn max(&self) -> Option<T> {
        self.max
    }

    // 2020 to 2022; from 2021; up to 90,000 km
    pub fn describe(&self) -> Option<String> {
        match (self.min, self.max) {
            (Some(min), Some(max)) if min == max => Some(min.to_string()),
            (Some(min), Some(max)) => Some(format!("{min} to {max}")),
            (Some(min), None) => Some(format!("from {min}")),
            (None, Some(max)) => Some(format!("up to {max}")),
            (None, None) => None,
        }
    }
}

// what Dubizzle's own filters hold a car to: only what the order won't bend on, as a car they drop is never seen
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CarFilters {
    bodies: Choices<Body>,
    years: Bounds<Year>,
    kilometres: Bounds<Kilometres>,
    specs: Choices<Specs>,
    transmissions: Choices<Transmission>,
    fuels: Choices<Fuel>,
    sellers: Choices<Seller>,
}

impl CarFilters {
    pub fn any() -> Self {
        Self {
            bodies: Choices::new(&[]),
            years: Bounds::any(),
            kilometres: Bounds::any(),
            specs: Choices::new(&[]),
            transmissions: Choices::new(&[]),
            fuels: Choices::new(&[]),
            sellers: Choices::new(&[]),
        }
    }

    pub fn with_bodies(self, bodies: Choices<Body>) -> Self {
        Self { bodies, ..self }
    }

    pub fn with_years(self, years: Bounds<Year>) -> Self {
        Self { years, ..self }
    }

    pub fn with_kilometres(self, kilometres: Bounds<Kilometres>) -> Self {
        Self { kilometres, ..self }
    }

    pub fn with_specs(self, specs: Choices<Specs>) -> Self {
        Self { specs, ..self }
    }

    pub fn with_transmissions(self, transmissions: Choices<Transmission>) -> Self {
        Self {
            transmissions,
            ..self
        }
    }

    pub fn with_fuels(self, fuels: Choices<Fuel>) -> Self {
        Self { fuels, ..self }
    }

    pub fn with_sellers(self, sellers: Choices<Seller>) -> Self {
        Self { sellers, ..self }
    }

    pub fn bodies(&self) -> &Choices<Body> {
        &self.bodies
    }

    pub fn years(&self) -> &Bounds<Year> {
        &self.years
    }

    pub fn kilometres(&self) -> &Bounds<Kilometres> {
        &self.kilometres
    }

    pub fn specs(&self) -> &Choices<Specs> {
        &self.specs
    }

    pub fn transmissions(&self) -> &Choices<Transmission> {
        &self.transmissions
    }

    pub fn fuels(&self) -> &Choices<Fuel> {
        &self.fuels
    }

    pub fn sellers(&self) -> &Choices<Seller> {
        &self.sellers
    }

    // all but the bodies, which say what is sought rather than narrow it
    pub fn describe_narrowing(&self) -> Vec<String> {
        [
            self.years.describe(),
            self.kilometres.describe(),
            self.specs.describe(),
            self.transmissions.describe(),
            self.fuels.describe(),
            self.sellers.describe().map(|sellers| format!("sold by {sellers}")),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_dubizzle_cant_filter_by_is_refused_in_the_words_it_was_asked_in() {
        let unlisted = Choices::<Fuel>::named(&["Petrol".to_owned(), "Steam".to_owned()]);
        let crossed = Bounds::<Year>::new(Some(2022), Some(2020));

        assert_eq!(
            unlisted.unwrap_err().to_string(),
            "a car's fuel of \"Steam\", which Dubizzle doesn't list"
        );
        assert_eq!(
            crossed.unwrap_err().to_string(),
            "a car's year from 2022 to 2020, which nothing fits"
        );
    }
}
