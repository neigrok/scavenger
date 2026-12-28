use std::collections::BTreeSet;

use dubizzle_domain::filters::car::{CarFilters, Seller};
use dubizzle_domain::filters::goods::{Age, Condition, GoodsFilters, Usage};
use dubizzle_domain::filters::home::{Completion, Furnishing, HomeFilters, HomeKind, Lister};
use dubizzle_domain::filters::limits::{Bounds, Choice, Choices, Figure};
use dubizzle_domain::filters::rental_car::RentalCarFilters;
use dubizzle_domain::listing::Aed;
use dubizzle_domain::search::{Search, Section, Sought};

// a search's section and filters, each a condition by the names Dubizzle's index gives them. It answers a name it doesn't
// know with no listings rather than an error, so the live tests in lib.rs try every name
pub struct NativeFilters {
    conditions: Vec<String>,
}

impl NativeFilters {
    pub fn new(sought: &Sought) -> Self {
        match sought {
            Sought::Motors(car) => Self::for_cars(car),
            Sought::RentalCars(car) => Self::for_rental_cars(car),
            Sought::PropertyForRent(home) => Self::for_homes("property-for-rent/residential", home),
            Sought::PropertyForSale(home) => Self::for_homes("property-for-sale/residential", home),
            Sought::Classifieds(goods) => Self::for_goods(goods),
        }
    }

    // a new car lists 0 km, so it is within any most
    fn for_cars(car: &CarFilters) -> Self {
        let sellers = car.sellers().chosen().iter().flat_map(|seller| match seller {
            Seller::Owner => vec!["seller_type:OW".to_owned()],
            // a dealership's certified cars are listed apart
            Seller::Dealer => vec!["seller_type:DL".to_owned(), "seller_type:DS".to_owned()],
        });

        Self {
            conditions: vec![
                "category_v2.slug_paths:\"motors\"".to_owned(),
                "NOT category_v2.slug_paths:\"motors/rental-cars\"".to_owned(),
            ],
        }
        .with_any_of(details("Body Type", car.bodies()))
        .with_bounds("year", car.years())
        .with_bounds("kilometers", car.kilometres())
        .with_any_of(details("Regional Specs", car.specs()))
        .with_any_of(details("Transmission Type", car.transmissions()))
        .with_any_of(details("Fuel Type", car.fuels()))
        .with_any_of(details("Seating Capacity", car.seats()))
        .with_any_of(details("Exterior Color", car.colours()))
        .with_any_of(sellers.collect())
    }

    fn for_rental_cars(car: &RentalCarFilters) -> Self {
        Self {
            conditions: vec!["category_v2.slug_paths:\"motors/rental-cars\"".to_owned()],
        }
        .with_any_of(details("Body Type", car.bodies()))
        .with_bounds("year", car.years())
        .with_any_of(details("Transmission Type", car.transmissions()))
        .with_any_of(details("Fuel Type", car.fuels()))
        .with_any_of(details("Seating Capacity", car.seats()))
        .with_any_of(details("Exterior Color", car.colours()))
    }

    fn for_homes(section: &str, home: &HomeFilters) -> Self {
        let kinds = home.kinds().chosen().iter().flat_map(|kind| match kind {
            // what is an apartment for sale is an "apartmentflat" for rent
            HomeKind::Apartment => vec!["apartment", "apartmentflat"],
            HomeKind::Villa => vec!["villahouse"],
            HomeKind::Townhouse => vec!["townhouse"],
            HomeKind::Penthouse => vec!["penthouse"],
            HomeKind::HotelApartment => vec!["hotel-apartment"],
            HomeKind::VillaCompound => vec!["villa-compound"],
            HomeKind::Building => vec!["residential-building"],
            HomeKind::Floor => vec!["residential-floor"],
        });
        let kinds = kinds.map(|kind| format!("categories_v2.slug_paths:\"{section}/{kind}\""));
        let furnishings = home.furnishings().chosen().iter().map(|furnishing| match furnishing {
            Furnishing::Furnished => "furnished:true".to_owned(),
            Furnishing::Unfurnished => "furnished:false".to_owned(),
        });
        let completions = home.completions().chosen().iter().map(|completion| match completion {
            Completion::Ready => "completion_status:completed".to_owned(),
            Completion::OffPlan => "completion_status:off_plan".to_owned(),
        });
        let listers = home.listers().chosen().iter().map(|lister| match lister {
            Lister::Agent => "listed_by.value:AG".to_owned(),
            Lister::Landlord => "listed_by.value:LA".to_owned(),
        });

        Self {
            conditions: vec![format!("categories_v2.slug_paths:\"{section}\"")],
        }
        .with_any_of(kinds.collect())
        .with_bounds("bedrooms", home.bedrooms())
        .with_bounds("bathrooms", home.bathrooms())
        .with_bounds("size", home.size())
        .with_any_of(furnishings.collect())
        .with_any_of(completions.collect())
        .with_any_of(listers.collect())
    }

    // what kinds of things say differs: a phone tells no usage, a pet nothing at all. So what isn't wanted is left out,
    // rather than what is wanted asked for, and a thing that doesn't say stays in
    fn for_goods(goods: &GoodsFilters) -> Self {
        // a phone is new, pre-owned or refurbished instead of used so much, and one called new with a worn battery isn't
        let usages = unwanted(goods.usages(), |usage| {
            let used = |name: &'static str| {
                vec![
                    ("Usage", name),
                    ("Condition", "Pre Owned"),
                    ("Condition", "Refurbished"),
                    ("Percentage Of Battery Health", "Below 85%"),
                ]
            };

            match usage {
                Usage::Never => vec![("Usage", "Never Used"), ("Condition", "New")],
                Usage::Once => used("Used Once"),
                Usage::Light => used("Light Usage"),
                Usage::Normal => used("Normal Usage"),
                Usage::Heavy => used("Heavy Usage"),
            }
        });
        // a phone's age is told in whole years, each of which may fall into either of two of these
        let ages = unwanted(goods.ages(), |age| match age {
            Age::BrandNew => vec![("Age", "Brand New")],
            Age::UnderAMonth => vec![("Age", "0-1 month")],
            Age::UnderSixMonths => vec![("Age", "1-6 months")],
            Age::UnderAYear => vec![("Age", "6-12 months"), ("Age", "1 Year")],
            Age::UnderTwoYears => vec![("Age", "1-2 years"), ("Age", "1 Year"), ("Age", "2 Years")],
            Age::UnderFiveYears => vec![
                ("Age", "2-5 years"),
                ("Age", "2 Years"),
                ("Age", "3 Years"),
                ("Age", "More Than 3 Years"),
            ],
            Age::UnderTenYears => vec![("Age", "5-10 years"), ("Age", "More Than 3 Years")],
            Age::TenYearsAndMore => vec![("Age", "10+ years"), ("Age", "More Than 3 Years")],
        });
        let conditions = unwanted(goods.conditions(), |condition| match condition {
            Condition::Flawless => vec![("Condition", "Flawless")],
            Condition::Excellent => vec![("Condition", "Excellent")],
            Condition::Good => vec![("Condition", "Good")],
            Condition::Average => vec![("Condition", "Average")],
            Condition::Poor => vec![("Condition", "Poor"), ("Condition", "Scrap")],
        });

        let mut native = Self {
            conditions: vec!["category_v2.slug_paths:\"classified\"".to_owned()],
        };
        native.conditions.extend(usages.into_iter().chain(ages).chain(conditions));

        native
    }

    pub fn with_condition(mut self, condition: String) -> Self {
        self.conditions.push(condition);
        self
    }

    // a rental car states what it asks a day, a week and a month, or some of them, and is priced by the longest it shows:
    // one that any of the three could bring within the most is let through, and `Search::admits` settles it
    pub fn with_max_price(self, search: &Search) -> Self {
        let Some(max_price) = search.max_price().map(Aed::value) else {
            return self;
        };

        match search.section() {
            Section::RentalCars => {
                let week = max_price.div_ceil(4);
                let day = max_price.div_ceil(30);

                self.with_condition(format!(
                    "(monthly_rental_price<={max_price} OR weekly_rental_price<={week} OR daily_rental_price<={day})"
                ))
            }
            Section::Motors
            | Section::PropertyForRent
            | Section::PropertyForSale
            | Section::Classifieds => self.with_condition(format!("price<={max_price}")),
        }
    }

    pub fn written(&self) -> String {
        self.conditions.join(" AND ")
    }

    fn with_bounds<T: Figure>(mut self, name: &str, bounds: &Bounds<T>) -> Self {
        let min = bounds.min().map(|min| format!("{name}>={}", min.value()));
        let max = bounds.max().map(|max| format!("{name}<={}", max.value()));

        self.conditions.extend(min.into_iter().chain(max));
        self
    }

    fn with_any_of(self, alternatives: Vec<String>) -> Self {
        match alternatives.as_slice() {
            [] => self,
            alternatives => self.with_condition(format!("({})", alternatives.join(" OR "))),
        }
    }
}

fn detail(name: &str, value: &str) -> String {
    format!("\"details.{name}.en.value\":\"{value}\"")
}

fn details<T: Choice>(name: &str, choices: &Choices<T>) -> Vec<String> {
    choices.names().iter().map(|value| detail(name, value)).collect()
}

// a condition against each detail that only what wasn't chosen has
fn unwanted<T: Choice>(
    choices: &Choices<T>,
    listed: fn(T) -> Vec<(&'static str, &'static str)>,
) -> Vec<String> {
    if choices.is_any() {
        return Vec::new();
    }

    let wanted = choices.chosen().iter().copied().flat_map(listed).collect::<BTreeSet<_>>();
    let all = T::all().iter().copied().flat_map(listed).collect::<BTreeSet<_>>();

    let unwanted = all.difference(&wanted);
    unwanted.map(|(name, value)| format!("NOT {}", detail(name, value))).collect()
}

#[cfg(test)]
mod tests {
    use dubizzle_domain::filters::car::Specs;
    use dubizzle_domain::filters::vehicle::{Body, Fuel, Seats, Transmission};

    use super::*;

    #[test]
    fn a_car_is_asked_for_by_its_figures_and_by_any_of_each_list() {
        let car = CarFilters::any()
            .with_bodies(Choices::new(&[Body::Sedan, Body::Hatchback]))
            .with_years(Bounds::new(Some(2020), Some(2022)).unwrap())
            .with_kilometres(Bounds::new(None, Some(90000)).unwrap())
            .with_specs(Choices::new(&[Specs::Gcc]))
            .with_transmissions(Choices::new(&[Transmission::Automatic]))
            .with_fuels(Choices::new(&[Fuel::Petrol]))
            .with_sellers(Choices::new(&[Seller::Dealer]));

        assert_eq!(
            NativeFilters::new(&Sought::Motors(car)).written(),
            "category_v2.slug_paths:\"motors\" AND NOT category_v2.slug_paths:\"motors/rental-cars\" AND \
             (\"details.Body Type.en.value\":\"Sedan\" OR \"details.Body Type.en.value\":\"Hatchback\") AND \
             year>=2020 AND year<=2022 AND kilometers<=90000 AND \
             (\"details.Regional Specs.en.value\":\"GCC Specs\") AND \
             (\"details.Transmission Type.en.value\":\"Automatic Transmission\") AND \
             (\"details.Fuel Type.en.value\":\"Petrol\") AND (seller_type:DL OR seller_type:DS)"
        );
    }

    #[test]
    fn a_rental_car_is_within_the_most_by_any_of_its_three_rents() {
        let car = RentalCarFilters::any().with_seats(Choices::new(&[Seats::Seven]));
        let search = Search::new(Section::RentalCars, "", Some(Aed::new(3000)), None)
            .with_sought(Sought::RentalCars(car));

        assert_eq!(
            NativeFilters::new(search.sought()).with_max_price(&search).written(),
            "category_v2.slug_paths:\"motors/rental-cars\" AND (\"details.Seating Capacity.en.value\":\"7 Seater\") \
             AND (monthly_rental_price<=3000 OR weekly_rental_price<=750 OR daily_rental_price<=100)"
        );
    }

    #[test]
    fn a_home_is_asked_for_by_its_kind_within_its_own_section() {
        let home = HomeFilters::any()
            .with_kinds(Choices::new(&[HomeKind::Apartment, HomeKind::Penthouse]))
            .with_bedrooms(Bounds::new(Some(2), Some(2)).unwrap())
            .with_furnishings(Choices::new(&[Furnishing::Furnished]))
            .with_completions(Choices::new(&[Completion::Ready]))
            .with_listers(Choices::new(&[Lister::Landlord]));

        assert_eq!(
            NativeFilters::new(&Sought::PropertyForRent(home)).written(),
            "categories_v2.slug_paths:\"property-for-rent/residential\" AND \
             (categories_v2.slug_paths:\"property-for-rent/residential/apartment\" OR \
             categories_v2.slug_paths:\"property-for-rent/residential/apartmentflat\" OR \
             categories_v2.slug_paths:\"property-for-rent/residential/penthouse\") AND \
             bedrooms>=2 AND bedrooms<=2 AND (furnished:true) AND (completion_status:completed) AND \
             (listed_by.value:LA)"
        );
    }

    #[test]
    fn a_thing_that_says_nothing_of_its_use_isnt_left_out_with_the_used_ones() {
        let goods = GoodsFilters::any().with_usages(Choices::new(&[Usage::Never])).with_ages(
            Choices::new(&[
                Age::BrandNew,
                Age::UnderAMonth,
                Age::UnderSixMonths,
                Age::UnderAYear,
                Age::UnderTwoYears,
            ]),
        );

        assert_eq!(
            NativeFilters::new(&Sought::Classifieds(goods)).written(),
            "category_v2.slug_paths:\"classified\" AND \
             NOT \"details.Condition.en.value\":\"Pre Owned\" AND \
             NOT \"details.Condition.en.value\":\"Refurbished\" AND \
             NOT \"details.Percentage Of Battery Health.en.value\":\"Below 85%\" AND \
             NOT \"details.Usage.en.value\":\"Heavy Usage\" AND \
             NOT \"details.Usage.en.value\":\"Light Usage\" AND \
             NOT \"details.Usage.en.value\":\"Normal Usage\" AND \
             NOT \"details.Usage.en.value\":\"Used Once\" AND \
             NOT \"details.Age.en.value\":\"10+ years\" AND \
             NOT \"details.Age.en.value\":\"2-5 years\" AND \
             NOT \"details.Age.en.value\":\"3 Years\" AND \
             NOT \"details.Age.en.value\":\"5-10 years\" AND \
             NOT \"details.Age.en.value\":\"More Than 3 Years\""
        );
    }
}
