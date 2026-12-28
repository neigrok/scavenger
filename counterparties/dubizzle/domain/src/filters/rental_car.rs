use crate::filters::limits::{Bounds, Choices};
use crate::filters::vehicle::{Body, Colour, Fuel, Seats, Transmission, Year};

// what a car for rent is held to: Dubizzle lists no kilometres for one, and no specs
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RentalCarFilters {
    bodies: Choices<Body>,
    years: Bounds<Year>,
    transmissions: Choices<Transmission>,
    fuels: Choices<Fuel>,
    seats: Choices<Seats>,
    colours: Choices<Colour>,
}

impl RentalCarFilters {
    pub fn any() -> Self {
        Self {
            bodies: Choices::any(),
            years: Bounds::any(),
            transmissions: Choices::any(),
            fuels: Choices::any(),
            seats: Choices::any(),
            colours: Choices::any(),
        }
    }

    pub fn with_bodies(self, bodies: Choices<Body>) -> Self {
        Self { bodies, ..self }
    }

    pub fn with_years(self, years: Bounds<Year>) -> Self {
        Self { years, ..self }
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

    pub fn bodies(&self) -> &Choices<Body> {
        &self.bodies
    }

    pub fn years(&self) -> &Bounds<Year> {
        &self.years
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

    // all but the bodies, which say what is sought rather than narrow it
    pub fn describe(&self) -> Vec<String> {
        [
            self.years.describe(),
            self.transmissions.describe(),
            self.fuels.describe(),
            self.seats.describe(),
            self.colours.describe(),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}
