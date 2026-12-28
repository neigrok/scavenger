use dubizzle_domain::filters::limits::FilterError;
use dubizzle_domain::listing::Aed;
use dubizzle_domain::search::{Emirate, Search, Sought};
use serde::{Deserialize, Serialize};

use crate::filters_json::{CarJson, GoodsJson, HomeJson, RentalCarJson};

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SearchError {
    #[error("a search by {0}")]
    Filter(#[from] FilterError),
    #[error("a search in the emirate \"{0}\"")]
    Emirate(String),
}

// a search as the model answers it and as the store keeps it: its section's own filters lie beside its words
#[derive(Serialize, Deserialize)]
pub struct SearchJson {
    #[serde(flatten)]
    sought: SoughtJson,
    words: String,
    max_price_aed: Option<u64>,
    emirate: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "section", rename_all = "kebab-case")]
enum SoughtJson {
    Motors(CarJson),
    RentalCars(RentalCarJson),
    PropertyForRent(HomeJson),
    PropertyForSale(HomeJson),
    Classifieds(GoodsJson),
}

impl From<&Search> for SearchJson {
    fn from(search: &Search) -> Self {
        let sought = match search.sought() {
            Sought::Motors(car) => SoughtJson::Motors(car.into()),
            Sought::RentalCars(car) => SoughtJson::RentalCars(car.into()),
            Sought::PropertyForRent(home) => SoughtJson::PropertyForRent(home.into()),
            Sought::PropertyForSale(home) => SoughtJson::PropertyForSale(home.into()),
            Sought::Classifieds(goods) => SoughtJson::Classifieds(goods.into()),
        };

        Self {
            sought,
            words: search.words().to_owned(),
            max_price_aed: search.max_price().map(Aed::value),
            emirate: search.emirate().map(|emirate| emirate.slug().to_owned()),
        }
    }
}

impl SearchJson {
    pub fn into_search(self) -> Result<Search, SearchError> {
        let sought = match self.sought {
            SoughtJson::Motors(car) => Sought::Motors(car.into_filters()?),
            SoughtJson::RentalCars(car) => Sought::RentalCars(car.into_filters()?),
            SoughtJson::PropertyForRent(home) => Sought::PropertyForRent(home.into_filters()?),
            SoughtJson::PropertyForSale(home) => Sought::PropertyForSale(home.into_filters()?),
            SoughtJson::Classifieds(goods) => Sought::Classifieds(goods.into_filters()?),
        };
        let emirate = match self.emirate {
            Some(slug) => Some(Emirate::parse(&slug).ok_or(SearchError::Emirate(slug))?),
            None => None,
        };
        let max_price = self.max_price_aed.map(Aed::new);

        Ok(Search::new(sought.section(), &self.words, max_price, emirate).with_sought(sought))
    }
}

#[cfg(test)]
mod tests {
    use dubizzle_domain::filters::car::{CarFilters, Seller, Specs};
    use dubizzle_domain::filters::goods::{Age, Condition, GoodsFilters, Usage};
    use dubizzle_domain::filters::home::{Completion, Furnishing, HomeFilters, HomeKind, Lister};
    use dubizzle_domain::filters::limits::{Bounds, Choices};
    use dubizzle_domain::filters::rental_car::RentalCarFilters;
    use dubizzle_domain::filters::vehicle::{Body, Colour, Fuel, Seats, Transmission};
    use dubizzle_domain::search::Section;

    use super::*;

    #[test]
    fn every_filter_of_every_section_comes_back_as_it_was_written() {
        let car = CarFilters::any()
            .with_bodies(Choices::new(&[Body::Sedan]))
            .with_years(Bounds::new(Some(2020), Some(2022)).unwrap())
            .with_kilometres(Bounds::new(Some(1000), Some(90000)).unwrap())
            .with_specs(Choices::new(&[Specs::Gcc]))
            .with_transmissions(Choices::new(&[Transmission::Manual]))
            .with_fuels(Choices::new(&[Fuel::PlugInHybrid]))
            .with_seats(Choices::new(&[Seats::Five]))
            .with_colours(Choices::new(&[Colour::White]))
            .with_sellers(Choices::new(&[Seller::Owner]));
        let rental_car = RentalCarFilters::any()
            .with_bodies(Choices::new(&[Body::Suv]))
            .with_years(Bounds::new(Some(2024), Some(2026)).unwrap())
            .with_transmissions(Choices::new(&[Transmission::Automatic]))
            .with_fuels(Choices::new(&[Fuel::Electric]))
            .with_seats(Choices::new(&[Seats::Seven]))
            .with_colours(Choices::new(&[Colour::Black]));
        let home = HomeFilters::any()
            .with_kinds(Choices::new(&[HomeKind::Villa]))
            .with_bedrooms(Bounds::new(Some(2), Some(3)).unwrap())
            .with_bathrooms(Bounds::new(Some(1), Some(4)).unwrap())
            .with_size(Bounds::new(Some(1000), Some(2000)).unwrap())
            .with_furnishings(Choices::new(&[Furnishing::Furnished]))
            .with_completions(Choices::new(&[Completion::OffPlan]))
            .with_listers(Choices::new(&[Lister::Landlord]));
        let goods = GoodsFilters::any()
            .with_usages(Choices::new(&[Usage::Never]))
            .with_ages(Choices::new(&[Age::BrandNew]))
            .with_conditions(Choices::new(&[Condition::Flawless]));
        let searches = [
            Sought::Motors(car),
            Sought::RentalCars(rental_car),
            Sought::PropertyForRent(home.clone()),
            Sought::PropertyForSale(home),
            Sought::Classifieds(goods),
        ]
        .map(|sought| {
            Search::new(
                sought.section(),
                "anything",
                Some(Aed::new(1000)),
                Some(Emirate::Dubai),
            )
            .with_sought(sought)
        });

        let read = searches.each_ref().map(|search| {
            let written = serde_json::to_string(&SearchJson::from(search)).unwrap();

            serde_json::from_str::<SearchJson>(&written).unwrap().into_search().unwrap()
        });

        assert_eq!(read, searches);
    }

    #[test]
    fn a_search_kept_before_there_were_filters_reads_still() {
        let kept = r#"{"section": "motors", "words": "", "bodies": ["Sedan"], "max_price_aed": 40000, "emirate": null}"#;

        let read = serde_json::from_str::<SearchJson>(kept).unwrap().into_search().unwrap();

        assert_eq!(
            read,
            Search::new(Section::Motors, "", Some(Aed::new(40000)), None).with_sought(
                Sought::Motors(CarFilters::any().with_bodies(Choices::new(&[Body::Sedan])))
            )
        );
    }
}
