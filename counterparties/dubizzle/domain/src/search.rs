use std::collections::BTreeSet;

use crate::listing::{Aed, Listing};

// where on Dubizzle a search looks: each section lists its own kind of thing, under its own filters
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Section {
    // cars, motorcycles, boats and every other vehicle, for sale
    Motors,
    // cars to rent by the day, week or month: a price is the rent for a month
    RentalCars,
    // homes and commercial space to rent: a price is the rent for a year
    PropertyForRent,
    PropertyForSale,
    // everything else for sale: furniture, electronics, phones, home and garden, and so on
    Classifieds,
}

impl Section {
    pub fn all() -> [Section; 5] {
        [
            Section::Motors,
            Section::RentalCars,
            Section::PropertyForRent,
            Section::PropertyForSale,
            Section::Classifieds,
        ]
    }

    pub fn parse(slug: &str) -> Option<Section> {
        Section::all().into_iter().find(|section| section.slug() == slug)
    }

    pub fn slug(self) -> &'static str {
        match self {
            Section::Motors => "motors",
            Section::RentalCars => "rental-cars",
            Section::PropertyForRent => "property-for-rent",
            Section::PropertyForSale => "property-for-sale",
            Section::Classifieds => "classifieds",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Section::Motors => "Motors",
            Section::RentalCars => "Rental Cars",
            Section::PropertyForRent => "Property for Rent",
            Section::PropertyForSale => "Property for Sale",
            Section::Classifieds => "Classifieds",
        }
    }

    // the time a rent is for, as the section's prices state it; a price to buy is for good
    pub fn rent_period(self) -> Option<&'static str> {
        match self {
            Section::RentalCars => Some("a month"),
            Section::PropertyForRent => Some("a year"),
            Section::Motors | Section::PropertyForSale | Section::Classifieds => None,
        }
    }

    // the same time, as a market names it: a price per month
    pub fn rent_per(self) -> Option<&'static str> {
        match self {
            Section::RentalCars => Some("month"),
            Section::PropertyForRent => Some("year"),
            Section::Motors | Section::PropertyForSale | Section::Classifieds => None,
        }
    }

    // 40,000 AED for a thing to buy, 2,000 AED a month for a rent
    pub fn written_price(self, price: Aed) -> String {
        match self.rent_period() {
            Some(period) => format!("{price} {period}"),
            None => price.to_string(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Emirate {
    AbuDhabi,
    Ajman,
    Dubai,
    Fujairah,
    RasAlKhaimah,
    Sharjah,
    UmmAlQuwain,
}

impl Emirate {
    pub fn all() -> [Emirate; 7] {
        [
            Emirate::AbuDhabi,
            Emirate::Ajman,
            Emirate::Dubai,
            Emirate::Fujairah,
            Emirate::RasAlKhaimah,
            Emirate::Sharjah,
            Emirate::UmmAlQuwain,
        ]
    }

    pub fn parse(slug: &str) -> Option<Emirate> {
        Emirate::all().into_iter().find(|emirate| emirate.slug() == slug)
    }

    pub fn slug(self) -> &'static str {
        match self {
            Emirate::AbuDhabi => "abu-dhabi",
            Emirate::Ajman => "ajman",
            Emirate::Dubai => "dubai",
            Emirate::Fujairah => "fujairah",
            Emirate::RasAlKhaimah => "ras-al-khaimah",
            Emirate::Sharjah => "sharjah",
            Emirate::UmmAlQuwain => "umm-al-quwain",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Emirate::AbuDhabi => "Abu Dhabi",
            Emirate::Ajman => "Ajman",
            Emirate::Dubai => "Dubai",
            Emirate::Fujairah => "Fujairah",
            Emirate::RasAlKhaimah => "Ras Al Khaimah",
            Emirate::Sharjah => "Sharjah",
            Emirate::UmmAlQuwain => "Umm Al Quwain",
        }
    }
}

// what a car is built as, which its seller picks from a list and seldom writes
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

impl Body {
    pub fn all() -> [Body; 11] {
        [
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

    pub fn parse(name: &str) -> Option<Body> {
        Body::all().into_iter().find(|body| body.name() == name)
    }

    // as Dubizzle lists it
    pub fn name(self) -> &'static str {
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

// one search on Dubizzle, as its own search box and filters run it: the words typed, the bodies a car may have, the most
// it may cost, and the emirate it is in, or the whole UAE
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Search {
    section: Section,
    words: String,
    // none when any will do
    bodies: BTreeSet<Body>,
    max_price: Option<Aed>,
    emirate: Option<Emirate>,
}

impl Search {
    // words differing only in case or spacing are one search, so two orders asking alike share it
    pub fn new(
        section: Section,
        words: &str,
        max_price: Option<Aed>,
        emirate: Option<Emirate>,
    ) -> Self {
        Self {
            section,
            words: words.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase(),
            bodies: BTreeSet::new(),
            max_price,
            emirate,
        }
    }

    pub fn section(&self) -> Section {
        self.section
    }

    pub fn words(&self) -> &str {
        &self.words
    }

    pub fn bodies(&self) -> &BTreeSet<Body> {
        &self.bodies
    }

    pub fn max_price(&self) -> Option<Aed> {
        self.max_price
    }

    pub fn emirate(&self) -> Option<Emirate> {
        self.emirate
    }

    pub fn with_bodies(self, bodies: BTreeSet<Body>) -> Self {
        Self { bodies, ..self }
    }

    // whether nothing tells what it looks for from the rest of its section
    pub fn takes_all(&self) -> bool {
        self.words.is_empty() && self.bodies.is_empty()
    }

    pub fn with_max_price(self, max_price: Aed) -> Self {
        Self {
            max_price: Some(max_price),
            ..self
        }
    }

    // a market is of everything the search lists, whatever it costs
    pub fn without_max_price(self) -> Self {
        Self {
            max_price: None,
            ..self
        }
    }

    // Dubizzle filters by price, but a listing is checked again as it is read: one without a price is the
    // owner's to judge
    pub fn admits(&self, listing: &Listing) -> bool {
        match (self.max_price, listing.price()) {
            (Some(max_price), Some(price)) => price <= max_price,
            (Some(_), None) | (None, _) => true,
        }
    }

    // "toyota corolla" in Motors, up to 40,000 AED, in Dubai; any Sedan or Hatchback in Motors, anywhere in the UAE
    pub fn describe(&self) -> String {
        let bodies = self.bodies.iter().map(|body| body.name()).collect::<Vec<_>>().join(" or ");
        let sought = match (self.words.as_str(), bodies.as_str()) {
            (words, "") => format!("\"{words}\""),
            ("", bodies) => format!("any {bodies}"),
            (words, bodies) => format!("\"{words}\", a {bodies},"),
        };
        let mut described = format!("{sought} in {}", self.section.name());

        if let Some(max_price) = self.max_price {
            let written = self.section.written_price(max_price);

            described.push_str(&format!(", up to {written}"));
        }

        match self.emirate {
            Some(emirate) => described.push_str(&format!(", in {}", emirate.name())),
            None => described.push_str(", anywhere in the UAE"),
        }

        described
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::listing::ListingId;

    #[test]
    fn words_said_alike_make_one_search() {
        let typed = Search::new(
            Section::Motors,
            "  Toyota   COROLLA ",
            Some(Aed::new(40000)),
            None,
        );
        let spoken = Search::new(
            Section::Motors,
            "toyota corolla",
            Some(Aed::new(40000)),
            None,
        );

        assert_eq!(typed, spoken);
        assert_eq!(typed.words(), "toyota corolla");
    }

    #[test]
    fn a_search_is_described_as_the_owner_would_say_it() {
        let in_dubai = Search::new(
            Section::Motors,
            "Toyota Corolla",
            Some(Aed::new(40000)),
            Some(Emirate::Dubai),
        );
        let anywhere = Search::new(Section::Classifieds, "corner sofa", None, None);
        let of_a_class = Search::new(Section::Motors, "", Some(Aed::new(40000)), None)
            .with_bodies(BTreeSet::from([Body::Hatchback, Body::Sedan]));
        let rented = Search::new(
            Section::RentalCars,
            "toyota corolla",
            Some(Aed::new(2500)),
            Some(Emirate::Dubai),
        );

        assert_eq!(
            in_dubai.describe(),
            "\"toyota corolla\" in Motors, up to 40,000 AED, in Dubai"
        );
        assert_eq!(
            anywhere.describe(),
            "\"corner sofa\" in Classifieds, anywhere in the UAE"
        );
        assert_eq!(
            of_a_class.describe(),
            "any Sedan or Hatchback in Motors, up to 40,000 AED, anywhere in the UAE"
        );
        assert_eq!(
            rented.describe(),
            "\"toyota corolla\" in Rental Cars, up to 2,500 AED a month, in Dubai"
        );
    }

    #[test]
    fn a_listing_priced_past_the_search_is_not_its_own() {
        let search = Search::new(Section::Motors, "corolla", Some(Aed::new(40000)), None);
        let listing = |price: Option<u64>| {
            Listing::new(
                ListingId::new("1"),
                "Toyota Corolla 2019",
                price.map(Aed::new),
                "https://uae.dubizzle.com/motors/1",
            )
        };

        let admitted = [Some(39000), Some(41000), None].map(|price| search.admits(&listing(price)));

        assert_eq!(admitted, [true, false, true]);
    }
}
