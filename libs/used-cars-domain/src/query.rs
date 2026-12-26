use crate::ad::{Ad, Aed, Kilometres, Transmission, Year};
use crate::catalogue::{BodySlug, Catalogue, CitySlug, MakeSlug, ModelSlug};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bounds<T> {
    min: Option<T>,
    max: Option<T>,
}

impl<T> Bounds<T> {
    pub fn new(min: Option<T>, max: Option<T>) -> Self {
        Self { min, max }
    }

    pub fn min(&self) -> Option<&T> {
        self.min.as_ref()
    }

    pub fn max(&self) -> Option<&T> {
        self.max.as_ref()
    }

    pub fn is_empty(&self) -> bool {
        self.min.is_none() && self.max.is_none()
    }

    pub fn ordered(&self) -> bool
    where
        T: PartialOrd,
    {
        match (&self.min, &self.max) {
            (Some(min), Some(max)) => min <= max,
            _ => true,
        }
    }

    pub fn contains(&self, value: &T) -> bool
    where
        T: PartialOrd,
    {
        let above_min = self.min.as_ref().is_none_or(|min| min <= value);
        let below_max = self.max.as_ref().is_none_or(|max| value <= max);

        above_min && below_max
    }
}

impl Bounds<Aed> {
    pub fn capped(self, cap: Aed) -> Self {
        let max = match self.max {
            Some(max) if max <= cap => Some(max),
            _ => Some(cap),
        };

        Self { max, ..self }
    }

    pub fn describe(&self) -> Option<String> {
        match (self.min, self.max) {
            (Some(min), Some(max)) if min == max => Some(format!("at {min}")),
            (Some(min), Some(max)) => Some(format!("from {min} to {max}")),
            (Some(min), None) => Some(format!("from {min}")),
            (None, Some(max)) => Some(format!("up to {max}")),
            (None, None) => None,
        }
    }
}

impl Bounds<Kilometres> {
    pub fn describe(&self) -> Option<String> {
        match (self.min, self.max) {
            (Some(min), Some(max)) => Some(format!("from {min} to {max}")),
            (Some(min), None) => Some(format!("from {min}")),
            (None, Some(max)) => Some(format!("up to {max}")),
            (None, None) => None,
        }
    }
}

impl Bounds<Year> {
    pub fn describe(&self) -> Option<String> {
        match (self.min, self.max) {
            (Some(min), Some(max)) if min == max => Some(format!("{min}")),
            (Some(min), Some(max)) => Some(format!("from {min} to {max}")),
            (Some(min), None) => Some(format!("{min} or newer")),
            (None, Some(max)) => Some(format!("{max} or older")),
            (None, None) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelChoice {
    make: MakeSlug,
    model: Option<ModelSlug>,
}

impl ModelChoice {
    pub fn new(make: MakeSlug, model: Option<ModelSlug>) -> Self {
        Self { make, model }
    }

    pub fn make(&self) -> &MakeSlug {
        &self.make
    }

    pub fn model(&self) -> Option<&ModelSlug> {
        self.model.as_ref()
    }

    fn fits(&self, ad: &Ad) -> bool {
        ad.make() == &self.make && self.model.as_ref().is_none_or(|model| ad.model() == model)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alternative {
    cities: Vec<CitySlug>,
    models: Vec<ModelChoice>,
    bodies: Vec<BodySlug>,
    year: Bounds<Year>,
    km: Bounds<Kilometres>,
    price: Bounds<Aed>,
    transmission: Option<Transmission>,
}

impl Alternative {
    pub fn new(
        cities: Vec<CitySlug>,
        models: Vec<ModelChoice>,
        bodies: Vec<BodySlug>,
        year: Bounds<Year>,
        km: Bounds<Kilometres>,
        price: Bounds<Aed>,
        transmission: Option<Transmission>,
    ) -> Self {
        Self {
            cities,
            models,
            bodies,
            year,
            km,
            price,
            transmission,
        }
    }

    pub fn cities(&self) -> &[CitySlug] {
        &self.cities
    }

    pub fn models(&self) -> &[ModelChoice] {
        &self.models
    }

    pub fn bodies(&self) -> &[BodySlug] {
        &self.bodies
    }

    pub fn year(&self) -> &Bounds<Year> {
        &self.year
    }

    pub fn km(&self) -> &Bounds<Kilometres> {
        &self.km
    }

    pub fn price(&self) -> &Bounds<Aed> {
        &self.price
    }

    pub fn transmission(&self) -> Option<Transmission> {
        self.transmission
    }

    pub fn admits(&self, ad: &Ad) -> bool {
        self.admits_without_price(ad) && self.price.contains(&ad.price())
    }

    pub fn misses_only_on_price(&self, ad: &Ad, tolerance: u8) -> bool {
        let Some(max) = self.price.max() else {
            return false;
        };

        if ad.price() <= *max {
            return false;
        }

        let allowed = max.amount() * i64::from(100 + tolerance) / 100;

        self.admits_without_price(ad) && ad.price().amount() <= allowed
    }

    pub fn narrows(&self) -> bool {
        !self.models.is_empty()
            || !self.bodies.is_empty()
            || !self.year.is_empty()
            || !self.km.is_empty()
            || !self.price.is_empty()
    }

    pub fn capped(self, cap: Aed) -> Self {
        Self {
            price: self.price.capped(cap),
            ..self
        }
    }

    pub fn describe(&self, catalogue: &Catalogue) -> String {
        let mut parts = vec![self.what(catalogue)];

        let bounds = [
            self.year.describe(),
            self.km.describe(),
            self.price.describe(),
            self.transmission.map(|gear| gear.named().to_owned()),
        ];

        parts.extend(bounds.into_iter().flatten());
        parts.push(self.where_to(catalogue));

        parts.join(", ")
    }

    fn admits_without_price(&self, ad: &Ad) -> bool {
        let city = self.cities.is_empty() || ad.city().is_some_and(|c| self.cities.contains(c));
        let model = self.models.is_empty() || self.models.iter().any(|choice| choice.fits(ad));
        let body = self.bodies.is_empty() || ad.body().is_some_and(|b| self.bodies.contains(b));
        let year = self.year.contains(&ad.year());
        let km = self.km.contains(&ad.km());
        let transmission = self.transmission.is_none_or(|gear| ad.transmission() == Some(gear));

        city && model && body && year && km && transmission
    }

    fn what(&self, catalogue: &Catalogue) -> String {
        let mut choices = Vec::new();

        for choice in &self.models {
            let make = catalogue
                .make_name(choice.make())
                .map_or_else(|| choice.make().title(), str::to_owned);

            let named = match choice.model() {
                Some(model) => {
                    let model = catalogue
                        .model_name(choice.make(), model)
                        .map_or_else(|| model.title(), str::to_owned);
                    format!("{make} {model}")
                }
                None => make,
            };

            choices.push(named_with_article(&named));
        }

        for body in &self.bodies {
            let body = catalogue.body_name(body).unwrap_or_else(|| body.as_str());

            choices.push(named_with_article(body));
        }

        if choices.is_empty() {
            return "a car".to_owned();
        }

        choices.join(" or ")
    }

    fn where_to(&self, catalogue: &Catalogue) -> String {
        if self.cities.is_empty() {
            return "anywhere in the UAE".to_owned();
        }

        let cities = self
            .cities
            .iter()
            .map(|city| catalogue.city_name(city).unwrap_or_else(|| city.as_str()).to_owned())
            .collect::<Vec<_>>()
            .join(" or ");

        format!("in {cities}")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CarQuery {
    alternatives: Vec<Alternative>,
}

impl CarQuery {
    pub fn new(alternatives: Vec<Alternative>) -> Self {
        Self { alternatives }
    }

    pub fn alternatives(&self) -> &[Alternative] {
        &self.alternatives
    }

    pub fn admits(&self, ad: &Ad) -> bool {
        self.alternatives.iter().any(|alternative| alternative.admits(ad))
    }

    pub fn misses_only_on_price(&self, ad: &Ad, tolerance: u8) -> bool {
        self.alternatives.iter().any(|alternative| alternative.misses_only_on_price(ad, tolerance))
    }

    pub fn capped(self, cap: Aed) -> Self {
        Self {
            alternatives: self
                .alternatives
                .into_iter()
                .map(|alternative| alternative.capped(cap))
                .collect(),
        }
    }

    pub fn describe(&self, catalogue: &Catalogue) -> String {
        self.alternatives
            .iter()
            .map(|alternative| alternative.describe(catalogue))
            .collect::<Vec<_>>()
            .join("; or ")
    }
}

pub fn named_with_article(word: &str) -> String {
    let mut letters = word.chars();
    let Some(first) = letters.next() else {
        return format!("a {word}");
    };

    let acronym = letters.next().is_some_and(|next| next.is_uppercase());
    let vowel = if acronym {
        "AEFHILMNORSX".contains(first)
    } else {
        "aeiou".contains(first.to_ascii_lowercase())
    };

    if vowel {
        format!("an {word}")
    } else {
        format!("a {word}")
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::ad::{Car, ListingId};
    use crate::catalogue::Make;
    use crate::market::Market;

    fn catalogue() -> Catalogue {
        let cities = BTreeMap::from([
            (CitySlug::new("dubai").unwrap(), "Dubai".to_owned()),
            (CitySlug::new("abudhabi").unwrap(), "Abu Dhabi".to_owned()),
        ]);

        let models = BTreeMap::from([(ModelSlug::new("camry").unwrap(), "Camry".to_owned())]);
        let makes = BTreeMap::from([(
            MakeSlug::new("toyota").unwrap(),
            Make::new("Toyota".to_owned(), models),
        )]);

        let bodies = BTreeMap::from([(BodySlug::new("suv").unwrap(), "SUV".to_owned())]);

        Catalogue::new(
            Market::new("CarSwitch", "carswitch.com", "condition"),
            cities,
            makes,
            bodies,
        )
    }

    fn camry(year: u16, km: u32, price: i64) -> Ad {
        let car = Car::new(
            MakeSlug::new("toyota").unwrap(),
            ModelSlug::new("camry").unwrap(),
            Year::new(year),
            Some(Transmission::Automatic),
            Some(BodySlug::new("suv").unwrap()),
        );

        Ad::new(
            ListingId::new("912717"),
            "https://carswitch.com/912717",
            Some(CitySlug::new("dubai").unwrap()),
            car,
            Kilometres::new(km),
            Aed::new(price),
        )
    }

    fn camry_query(cities: Vec<&str>, year: u16, price: i64) -> Alternative {
        Alternative::new(
            cities.iter().map(|city| CitySlug::new(city).unwrap()).collect(),
            vec![ModelChoice::new(
                MakeSlug::new("toyota").unwrap(),
                Some(ModelSlug::new("camry").unwrap()),
            )],
            Vec::new(),
            Bounds::new(Some(Year::new(year)), Some(Year::new(year))),
            Bounds::new(None, None),
            Bounds::new(None, Some(Aed::new(price))),
            None,
        )
    }

    #[test]
    fn an_ad_passes_when_it_passes_any_alternative() {
        let query = CarQuery::new(vec![
            camry_query(vec!["dubai"], 2020, 55000),
            camry_query(vec![], 2018, 40000),
        ]);

        assert!(query.admits(&camry(2020, 84000, 50000)));
        assert!(query.admits(&camry(2018, 84000, 39000)));
        assert!(!query.admits(&camry(2019, 84000, 39000)));
    }

    #[test]
    fn a_near_miss_is_a_price_over_the_cap_by_ten_percent_at_most() {
        let alternative = camry_query(vec!["dubai"], 2020, 55000);

        assert!(alternative.misses_only_on_price(&camry(2020, 84000, 60500), 10));
        assert!(!alternative.misses_only_on_price(&camry(2020, 84000, 60501), 10));
        assert!(!alternative.misses_only_on_price(&camry(2021, 84000, 60000), 10));
        assert!(!alternative.misses_only_on_price(&camry(2020, 84000, 55000), 10));
    }

    #[test]
    fn an_alternative_narrows_only_by_a_model_a_body_or_a_bound() {
        assert!(camry_query(vec![], 2020, 55000).narrows());

        let wide = Alternative::new(
            vec![CitySlug::new("dubai").unwrap()],
            Vec::new(),
            Vec::new(),
            Bounds::new(None, None),
            Bounds::new(None, None),
            Bounds::new(None, None),
            Some(Transmission::Automatic),
        );

        assert!(!wide.narrows());
    }

    #[test]
    fn an_alternative_is_written_as_a_owner_reads_it() {
        let catalogue = catalogue();

        let described = camry_query(vec!["dubai"], 2020, 55000).describe(&catalogue);

        assert_eq!(
            described,
            "a Toyota Camry, 2020, up to 55,000 AED, in Dubai"
        );
    }

    #[test]
    fn a_body_is_written_with_the_article_it_needs() {
        let catalogue = catalogue();

        let suv = Alternative::new(
            Vec::new(),
            Vec::new(),
            vec![BodySlug::new("suv").unwrap()],
            Bounds::new(None, None),
            Bounds::new(None, None),
            Bounds::new(None, Some(Aed::new(50000))),
            None,
        );

        assert_eq!(
            suv.describe(&catalogue),
            "an SUV, up to 50,000 AED, anywhere in the UAE"
        );
    }
}
