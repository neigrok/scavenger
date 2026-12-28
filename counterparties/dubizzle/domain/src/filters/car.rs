use crate::filters::limits::{Bounds, Choice, Choices};
use crate::filters::vehicle::{Body, Colour, Fuel, Kilometres, Seats, Transmission, Year};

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

// what a car, or another vehicle, for sale is held to
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CarFilters {
    bodies: Choices<Body>,
    years: Bounds<Year>,
    kilometres: Bounds<Kilometres>,
    specs: Choices<Specs>,
    transmissions: Choices<Transmission>,
    fuels: Choices<Fuel>,
    seats: Choices<Seats>,
    colours: Choices<Colour>,
    sellers: Choices<Seller>,
}

impl CarFilters {
    pub fn any() -> Self {
        Self {
            bodies: Choices::any(),
            years: Bounds::any(),
            kilometres: Bounds::any(),
            specs: Choices::any(),
            transmissions: Choices::any(),
            fuels: Choices::any(),
            seats: Choices::any(),
            colours: Choices::any(),
            sellers: Choices::any(),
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

    pub fn with_seats(self, seats: Choices<Seats>) -> Self {
        Self { seats, ..self }
    }

    pub fn with_colours(self, colours: Choices<Colour>) -> Self {
        Self { colours, ..self }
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

    pub fn seats(&self) -> &Choices<Seats> {
        &self.seats
    }

    pub fn colours(&self) -> &Choices<Colour> {
        &self.colours
    }

    pub fn sellers(&self) -> &Choices<Seller> {
        &self.sellers
    }

    // all but the bodies, which say what is sought rather than narrow it
    pub fn describe(&self) -> Vec<String> {
        [
            self.years.describe(),
            self.kilometres.describe(),
            self.specs.describe(),
            self.transmissions.describe(),
            self.fuels.describe(),
            self.seats.describe(),
            self.colours.describe(),
            self.sellers.describe().map(|sellers| format!("sold by {sellers}")),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}
