use std::fmt;

use counterparty_domain::fingerprint::Fingerprint;

use crate::catalogue::{BodySlug, CitySlug, MakeSlug, ModelSlug};
use crate::market::Market;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ListingId(String);

impl ListingId {
    pub fn new(id: &str) -> Self {
        Self(id.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ListingId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Aed(i64);

impl Aed {
    pub fn new(amount: i64) -> Self {
        Self(amount)
    }

    pub fn amount(self) -> i64 {
        self.0
    }
}

impl fmt::Display for Aed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} AED", grouped(self.0))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Kilometres(u32);

impl Kilometres {
    pub fn new(km: u32) -> Self {
        Self(km)
    }

    pub fn value(self) -> u32 {
        self.0
    }
}

impl fmt::Display for Kilometres {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} km", grouped(i64::from(self.0)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Year(u16);

impl Year {
    pub fn new(year: u16) -> Self {
        Self(year)
    }

    pub fn value(self) -> u16 {
        self.0
    }
}

impl fmt::Display for Year {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transmission {
    Automatic,
    Manual,
}

impl Transmission {
    pub fn named(&self) -> &'static str {
        match self {
            Transmission::Automatic => "automatic",
            Transmission::Manual => "manual",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Car {
    make: MakeSlug,
    model: ModelSlug,
    year: Year,
    transmission: Option<Transmission>,
    body: Option<BodySlug>,
}

impl Car {
    pub fn new(
        make: MakeSlug,
        model: ModelSlug,
        year: Year,
        transmission: Option<Transmission>,
        body: Option<BodySlug>,
    ) -> Self {
        Self {
            make,
            model,
            year,
            transmission,
            body,
        }
    }

    pub fn make(&self) -> &MakeSlug {
        &self.make
    }

    pub fn model(&self) -> &ModelSlug {
        &self.model
    }

    pub fn year(&self) -> Year {
        self.year
    }

    pub fn transmission(&self) -> Option<Transmission> {
        self.transmission
    }

    pub fn body(&self) -> Option<&BodySlug> {
        self.body.as_ref()
    }

    pub fn with_body(self, body: Option<BodySlug>) -> Self {
        Self { body, ..self }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ad {
    listing: ListingId,
    url: String,
    // none where the market doesn't say in which city a car stands
    city: Option<CitySlug>,
    car: Car,
    km: Kilometres,
    price: Aed,
}

impl Ad {
    pub fn new(
        listing: ListingId,
        url: &str,
        city: Option<CitySlug>,
        car: Car,
        km: Kilometres,
        price: Aed,
    ) -> Self {
        Self {
            listing,
            url: url.to_owned(),
            city,
            car,
            km,
            price,
        }
    }

    pub fn listing(&self) -> &ListingId {
        &self.listing
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn city(&self) -> Option<&CitySlug> {
        self.city.as_ref()
    }

    // all a list shows of it: while this stays the same its page needn't be opened again
    pub fn fingerprint(&self, market: Market) -> Fingerprint {
        let km = self.km.value().to_string();
        let price = self.price.amount().to_string();
        let year = self.year().value().to_string();

        Fingerprint::new(
            "used car 2",
            &[
                &market.key(),
                self.listing.as_str(),
                &self.url,
                self.city().map(CitySlug::as_str).unwrap_or_default(),
                self.make().as_str(),
                self.model().as_str(),
                &year,
                self.transmission().map(|gear| gear.named()).unwrap_or_default(),
                self.body().map(BodySlug::as_str).unwrap_or_default(),
                &km,
                &price,
            ],
        )
    }

    pub fn car(&self) -> &Car {
        &self.car
    }

    pub fn km(&self) -> Kilometres {
        self.km
    }

    pub fn price(&self) -> Aed {
        self.price
    }

    pub fn make(&self) -> &MakeSlug {
        self.car.make()
    }

    pub fn model(&self) -> &ModelSlug {
        self.car.model()
    }

    pub fn year(&self) -> Year {
        self.car.year()
    }

    pub fn transmission(&self) -> Option<Transmission> {
        self.car.transmission()
    }

    pub fn body(&self) -> Option<&BodySlug> {
        self.car.body()
    }

    pub fn with_body(self, body: Option<BodySlug>) -> Self {
        Self {
            car: self.car.with_body(body),
            ..self
        }
    }
}

pub fn grouped(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let groups = digits
        .as_bytes()
        .rchunks(3)
        .rev()
        .map(|group| std::str::from_utf8(group).unwrap_or_default())
        .collect::<Vec<_>>()
        .join(",");

    if value < 0 {
        format!("-{groups}")
    } else {
        groups
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_are_written_in_groups_of_three() {
        assert_eq!(Aed::new(55000).to_string(), "55,000 AED");
        assert_eq!(Aed::new(9).to_string(), "9 AED");
        assert_eq!(Kilometres::new(163800).to_string(), "163,800 km");
    }
}
