use std::collections::BTreeMap;

use used_cars_domain::catalogue::{BodySlug, Catalogue, CitySlug, Make, MakeSlug, ModelSlug};
use used_cars_domain::market::Market;

pub fn catalogue() -> Catalogue {
    let cities = BTreeMap::from([
        (CitySlug::new("dubai").unwrap(), "Dubai".to_owned()),
        (CitySlug::new("abudhabi").unwrap(), "Abu Dhabi".to_owned()),
    ]);
    let makes = BTreeMap::from([
        (
            MakeSlug::new("toyota").unwrap(),
            Make::new(
                "Toyota".to_owned(),
                BTreeMap::from([(ModelSlug::new("camry").unwrap(), "Camry".to_owned())]),
            ),
        ),
        (
            MakeSlug::new("chevrolet").unwrap(),
            Make::new(
                "Chevrolet".to_owned(),
                BTreeMap::from([(ModelSlug::new("tahoe").unwrap(), "Tahoe".to_owned())]),
            ),
        ),
    ]);
    let bodies = BTreeMap::from([(BodySlug::new("suv").unwrap(), "SUV".to_owned())]);

    Catalogue::new(
        Market::new("CarSwitch", "carswitch.com", "condition"),
        cities,
        makes,
        bodies,
    )
}
