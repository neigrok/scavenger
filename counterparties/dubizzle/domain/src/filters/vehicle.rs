use std::fmt;

use crate::filters::limits::{Choice, Figure};
use crate::listing::Grouped;

// what a car for sale and a car for rent are both told by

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
pub enum Seats {
    Two,
    Four,
    Five,
    Six,
    Seven,
    Eight,
    MoreThanEight,
}

impl Choice for Seats {
    const KIND: &'static str = "seats";

    fn all() -> &'static [Self] {
        &[
            Seats::Two,
            Seats::Four,
            Seats::Five,
            Seats::Six,
            Seats::Seven,
            Seats::Eight,
            Seats::MoreThanEight,
        ]
    }

    fn name(self) -> &'static str {
        match self {
            Seats::Two => "2 Seater",
            Seats::Four => "4 Seater",
            Seats::Five => "5 Seater",
            Seats::Six => "6 Seater",
            Seats::Seven => "7 Seater",
            Seats::Eight => "8 Seater",
            Seats::MoreThanEight => "8+ Seater",
        }
    }
}

// of a car's outside
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Colour {
    White,
    Black,
    Grey,
    Silver,
    Blue,
    Red,
    Green,
    Beige,
    Brown,
    Gold,
    Yellow,
    Orange,
    Teal,
    Burgundy,
    Maroon,
    Purple,
    Bronze,
    Other,
}

impl Choice for Colour {
    const KIND: &'static str = "colour";

    fn all() -> &'static [Self] {
        &[
            Colour::White,
            Colour::Black,
            Colour::Grey,
            Colour::Silver,
            Colour::Blue,
            Colour::Red,
            Colour::Green,
            Colour::Beige,
            Colour::Brown,
            Colour::Gold,
            Colour::Yellow,
            Colour::Orange,
            Colour::Teal,
            Colour::Burgundy,
            Colour::Maroon,
            Colour::Purple,
            Colour::Bronze,
            Colour::Other,
        ]
    }

    fn name(self) -> &'static str {
        match self {
            Colour::White => "White",
            Colour::Black => "Black",
            Colour::Grey => "Grey",
            Colour::Silver => "Silver",
            Colour::Blue => "Blue",
            Colour::Red => "Red",
            Colour::Green => "Green",
            Colour::Beige => "Beige",
            Colour::Brown => "Brown",
            Colour::Gold => "Gold",
            Colour::Yellow => "Yellow",
            Colour::Orange => "Orange",
            Colour::Teal => "Teal",
            Colour::Burgundy => "Burgundy",
            Colour::Maroon => "Maroon",
            Colour::Purple => "Purple",
            Colour::Bronze => "Bronze",
            Colour::Other => "Other Color",
        }
    }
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
