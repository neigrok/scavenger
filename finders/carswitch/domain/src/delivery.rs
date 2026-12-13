use crate::ad::Ad;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdPage {
    ad: Ad,
    url: String,
    name: String,
    car: String,
    record: String,
}

impl AdPage {
    pub fn new(ad: Ad, url: String, name: String, car: String, record: String) -> Self {
        Self {
            ad,
            url,
            name,
            car,
            record,
        }
    }

    pub fn ad(&self) -> &Ad {
        &self.ad
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn car(&self) -> &str {
        &self.car
    }

    pub fn record(&self) -> &str {
        &self.record
    }
}

// an ad at one price is one item to deliver: a price drop is delivered again, as another item
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveryKey(String);

impl DeliveryKey {
    pub fn new(ad: &Ad) -> Self {
        Self(format!(
            "carswitch:{}:{}",
            ad.listing(),
            ad.price().amount()
        ))
    }

    pub fn value(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ad::{Aed, Car, Kilometres, ListingId, Year};
    use crate::catalogue::{BodySlug, CitySlug, MakeSlug, ModelSlug};

    fn ad(price: i64) -> Ad {
        let car = Car::new(
            MakeSlug::new("lexus").unwrap(),
            ModelSlug::new("gx460").unwrap(),
            Year::new(2017),
            None,
            Some(BodySlug::new("suv").unwrap()),
        );

        Ad::new(
            ListingId::new(912717),
            CitySlug::new("dubai").unwrap(),
            car,
            Kilometres::new(163800),
            Aed::new(price),
        )
    }

    #[test]
    fn an_ad_is_keyed_by_its_listing_and_price() {
        let key = DeliveryKey::new(&ad(101000));

        assert_eq!(key.value(), "carswitch:912717:101000");
    }
}
