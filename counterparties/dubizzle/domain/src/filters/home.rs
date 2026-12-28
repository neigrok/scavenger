use std::fmt;

use crate::filters::limits::{Bounds, Choice, Choices, Figure};
use crate::listing::Grouped;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HomeKind {
    Apartment,
    Villa,
    Townhouse,
    Penthouse,
    HotelApartment,
    VillaCompound,
    Building,
    Floor,
}

impl Choice for HomeKind {
    const KIND: &'static str = "kind of home";

    fn all() -> &'static [Self] {
        &[
            HomeKind::Apartment,
            HomeKind::Villa,
            HomeKind::Townhouse,
            HomeKind::Penthouse,
            HomeKind::HotelApartment,
            HomeKind::VillaCompound,
            HomeKind::Building,
            HomeKind::Floor,
        ]
    }

    fn name(self) -> &'static str {
        match self {
            HomeKind::Apartment => "Apartment",
            HomeKind::Villa => "Villa",
            HomeKind::Townhouse => "Townhouse",
            HomeKind::Penthouse => "Penthouse",
            HomeKind::HotelApartment => "Hotel Apartment",
            HomeKind::VillaCompound => "Villa Compound",
            HomeKind::Building => "Residential Building",
            HomeKind::Floor => "Residential Floor",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Furnishing {
    Furnished,
    Unfurnished,
}

impl Choice for Furnishing {
    const KIND: &'static str = "furnishing";

    fn all() -> &'static [Self] {
        &[Furnishing::Furnished, Furnishing::Unfurnished]
    }

    fn name(self) -> &'static str {
        match self {
            Furnishing::Furnished => "Furnished",
            Furnishing::Unfurnished => "Unfurnished",
        }
    }
}

// whether it stands yet: a home for rent always does
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Completion {
    Ready,
    OffPlan,
}

impl Choice for Completion {
    const KIND: &'static str = "completion";

    fn all() -> &'static [Self] {
        &[Completion::Ready, Completion::OffPlan]
    }

    fn name(self) -> &'static str {
        match self {
            Completion::Ready => "Ready",
            Completion::OffPlan => "Off-Plan",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Lister {
    Agent,
    Landlord,
}

impl Choice for Lister {
    const KIND: &'static str = "lister";

    fn all() -> &'static [Self] {
        &[Lister::Agent, Lister::Landlord]
    }

    fn name(self) -> &'static str {
        match self {
            Lister::Agent => "Agent",
            Lister::Landlord => "Landlord",
        }
    }
}

// a studio has none
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Bedrooms(u32);

impl Figure for Bedrooms {
    const KIND: &'static str = "bedrooms";

    fn new(value: u32) -> Self {
        Self(value)
    }

    fn value(self) -> u32 {
        self.0
    }
}

impl fmt::Display for Bedrooms {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            0 => write!(f, "studio"),
            1 => write!(f, "1 bedroom"),
            many => write!(f, "{many} bedrooms"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Bathrooms(u32);

impl Figure for Bathrooms {
    const KIND: &'static str = "bathrooms";

    fn new(value: u32) -> Self {
        Self(value)
    }

    fn value(self) -> u32 {
        self.0
    }
}

impl fmt::Display for Bathrooms {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            1 => write!(f, "1 bathroom"),
            many => write!(f, "{many} bathrooms"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SquareFeet(u32);

impl Figure for SquareFeet {
    const KIND: &'static str = "size";

    fn new(value: u32) -> Self {
        Self(value)
    }

    fn value(self) -> u32 {
        self.0
    }
}

impl fmt::Display for SquareFeet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} sq ft", Grouped::new(u64::from(self.0)))
    }
}

// what a home, for rent or for sale, is held to
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HomeFilters {
    kinds: Choices<HomeKind>,
    bedrooms: Bounds<Bedrooms>,
    bathrooms: Bounds<Bathrooms>,
    size: Bounds<SquareFeet>,
    furnishings: Choices<Furnishing>,
    completions: Choices<Completion>,
    listers: Choices<Lister>,
}

impl HomeFilters {
    pub fn any() -> Self {
        Self {
            kinds: Choices::any(),
            bedrooms: Bounds::any(),
            bathrooms: Bounds::any(),
            size: Bounds::any(),
            furnishings: Choices::any(),
            completions: Choices::any(),
            listers: Choices::any(),
        }
    }

    pub fn with_kinds(self, kinds: Choices<HomeKind>) -> Self {
        Self { kinds, ..self }
    }

    pub fn with_bedrooms(self, bedrooms: Bounds<Bedrooms>) -> Self {
        Self { bedrooms, ..self }
    }

    pub fn with_bathrooms(self, bathrooms: Bounds<Bathrooms>) -> Self {
        Self { bathrooms, ..self }
    }

    pub fn with_size(self, size: Bounds<SquareFeet>) -> Self {
        Self { size, ..self }
    }

    pub fn with_furnishings(self, furnishings: Choices<Furnishing>) -> Self {
        Self {
            furnishings,
            ..self
        }
    }

    pub fn with_completions(self, completions: Choices<Completion>) -> Self {
        Self {
            completions,
            ..self
        }
    }

    pub fn with_listers(self, listers: Choices<Lister>) -> Self {
        Self { listers, ..self }
    }

    pub fn kinds(&self) -> &Choices<HomeKind> {
        &self.kinds
    }

    pub fn bedrooms(&self) -> &Bounds<Bedrooms> {
        &self.bedrooms
    }

    pub fn bathrooms(&self) -> &Bounds<Bathrooms> {
        &self.bathrooms
    }

    pub fn size(&self) -> &Bounds<SquareFeet> {
        &self.size
    }

    pub fn furnishings(&self) -> &Choices<Furnishing> {
        &self.furnishings
    }

    pub fn completions(&self) -> &Choices<Completion> {
        &self.completions
    }

    pub fn listers(&self) -> &Choices<Lister> {
        &self.listers
    }

    // all but the kinds, which say what is sought rather than narrow it
    pub fn describe(&self) -> Vec<String> {
        [
            self.bedrooms.describe(),
            self.bathrooms.describe(),
            self.size.describe(),
            self.furnishings.describe(),
            self.completions.describe(),
            self.listers.describe().map(|listers| format!("listed by {listers}")),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}
