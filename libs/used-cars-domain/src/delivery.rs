use crate::ad::Ad;
use crate::market::Market;

// an ad at one price is one item to deliver: a price drop is delivered again, as another item
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveryKey(String);

impl DeliveryKey {
    pub fn new(market: Market, ad: &Ad) -> Self {
        Self(format!(
            "{}:{}:{}",
            market.key(),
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
            ListingId::new("912717"),
            "https://carswitch.com/912717",
            Some(CitySlug::new("dubai").unwrap()),
            car,
            Kilometres::new(163800),
            Aed::new(price),
        )
    }

    #[test]
    fn an_ad_is_keyed_by_its_listing_and_price() {
        let key = DeliveryKey::new(
            Market::new("CarSwitch", "carswitch.com", "condition"),
            &ad(101000),
        );

        assert_eq!(key.value(), "carswitch:912717:101000");
    }
}
