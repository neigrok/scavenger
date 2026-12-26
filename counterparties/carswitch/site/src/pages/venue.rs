use used_cars_domain::ad::{ListingId, Year};
use used_cars_domain::catalogue::{CitySlug, MakeSlug, ModelSlug};

use web::Mismatch;

use crate::SITE;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Venue {
    pub city: CitySlug,
    pub make: MakeSlug,
    pub model: ModelSlug,
    pub year: Year,
    pub listing: ListingId,
}

impl Venue {
    pub fn of(url: &str) -> Result<Self, Mismatch> {
        let path = url
            .split("carswitch.com")
            .nth(1)
            .unwrap_or(url)
            .split(['?', '#'])
            .next()
            .unwrap_or_default();

        let parts = path.split('/').filter(|part| !part.is_empty()).collect::<Vec<_>>();

        let [city, kind, make, model, year, listing] = parts.as_slice() else {
            return Err(Mismatch::new(url, "an address that is not a car's page"));
        };

        if *kind != "used-car" {
            return Err(Mismatch::new(
                url,
                format!("an address of a {kind}, not a used car"),
            ));
        }

        Ok(Self {
            city: CitySlug::new(city).map_err(|error| Mismatch::new(url, error.to_string()))?,
            make: MakeSlug::new(make).map_err(|error| Mismatch::new(url, error.to_string()))?,
            model: ModelSlug::new(model).map_err(|error| Mismatch::new(url, error.to_string()))?,
            year: Year::new(
                year.parse::<u16>()
                    .map_err(|error| Mismatch::new(url, format!("a year {year}: {error}")))?,
            ),
            listing: ListingId::new(listing),
        })
    }

    pub fn url(&self) -> String {
        format!(
            "{SITE}/{}/used-car/{}/{}/{}/{}",
            self.city, self.make, self.model, self.year, self.listing
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cars_address_says_where_and_what_it_is() {
        let venue =
            Venue::of("https://carswitch.com/dubai/used-car/lexus/gx460/2017/912717").unwrap();

        assert_eq!(venue.city.as_str(), "dubai");
        assert_eq!(venue.make.as_str(), "lexus");
        assert_eq!(venue.model.as_str(), "gx460");
        assert_eq!(venue.year.value(), 2017);
        assert_eq!(venue.listing.as_str(), "912717");
    }

    #[test]
    fn a_search_address_is_not_a_car() {
        let mismatch = Venue::of("https://carswitch.com/uae/used-cars/search").unwrap_err();

        assert_eq!(
            mismatch.to_string(),
            "https://carswitch.com/uae/used-cars/search no longer parses: an address that is not \
             a car's page"
        );
    }
}
