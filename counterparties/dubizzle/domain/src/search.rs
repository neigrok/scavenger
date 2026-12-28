use crate::filters::car::CarFilters;
use crate::filters::goods::GoodsFilters;
use crate::filters::home::HomeFilters;
use crate::filters::rental_car::RentalCarFilters;
use crate::listing::{Aed, Listing};

// where on Dubizzle a search looks: each section lists its own kind of thing, under its own filters
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Section {
    // cars, motorcycles, boats and every other vehicle, for sale
    Motors,
    // cars to rent by the day, week or month: a price is the rent for a month
    RentalCars,
    // homes and commercial space to rent: a price is the rent for a year
    PropertyForRent,
    PropertyForSale,
    // everything else for sale: furniture, electronics, phones, home and garden, and so on
    Classifieds,
}

impl Section {
    pub fn all() -> [Section; 5] {
        [
            Section::Motors,
            Section::RentalCars,
            Section::PropertyForRent,
            Section::PropertyForSale,
            Section::Classifieds,
        ]
    }

    pub fn parse(slug: &str) -> Option<Section> {
        Section::all().into_iter().find(|section| section.slug() == slug)
    }

    pub fn slug(self) -> &'static str {
        match self {
            Section::Motors => "motors",
            Section::RentalCars => "rental-cars",
            Section::PropertyForRent => "property-for-rent",
            Section::PropertyForSale => "property-for-sale",
            Section::Classifieds => "classifieds",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Section::Motors => "Motors",
            Section::RentalCars => "Rental Cars",
            Section::PropertyForRent => "Property for Rent",
            Section::PropertyForSale => "Property for Sale",
            Section::Classifieds => "Classifieds",
        }
    }

    // the time a rent is for, as the section's prices state it; a price to buy is for good
    pub fn rent_period(self) -> Option<&'static str> {
        match self {
            Section::RentalCars => Some("a month"),
            Section::PropertyForRent => Some("a year"),
            Section::Motors | Section::PropertyForSale | Section::Classifieds => None,
        }
    }

    // the same time, as a market names it: a price per month
    pub fn rent_per(self) -> Option<&'static str> {
        match self {
            Section::RentalCars => Some("month"),
            Section::PropertyForRent => Some("year"),
            Section::Motors | Section::PropertyForSale | Section::Classifieds => None,
        }
    }

    // 40,000 AED for a thing to buy, 2,000 AED a month for a rent
    pub fn written_price(self, price: Aed) -> String {
        match self.rent_period() {
            Some(period) => format!("{price} {period}"),
            None => price.to_string(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Emirate {
    AbuDhabi,
    Ajman,
    Dubai,
    Fujairah,
    RasAlKhaimah,
    Sharjah,
    UmmAlQuwain,
}

impl Emirate {
    pub fn all() -> [Emirate; 7] {
        [
            Emirate::AbuDhabi,
            Emirate::Ajman,
            Emirate::Dubai,
            Emirate::Fujairah,
            Emirate::RasAlKhaimah,
            Emirate::Sharjah,
            Emirate::UmmAlQuwain,
        ]
    }

    pub fn parse(slug: &str) -> Option<Emirate> {
        Emirate::all().into_iter().find(|emirate| emirate.slug() == slug)
    }

    pub fn slug(self) -> &'static str {
        match self {
            Emirate::AbuDhabi => "abu-dhabi",
            Emirate::Ajman => "ajman",
            Emirate::Dubai => "dubai",
            Emirate::Fujairah => "fujairah",
            Emirate::RasAlKhaimah => "ras-al-khaimah",
            Emirate::Sharjah => "sharjah",
            Emirate::UmmAlQuwain => "umm-al-quwain",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Emirate::AbuDhabi => "Abu Dhabi",
            Emirate::Ajman => "Ajman",
            Emirate::Dubai => "Dubai",
            Emirate::Fujairah => "Fujairah",
            Emirate::RasAlKhaimah => "Ras Al Khaimah",
            Emirate::Sharjah => "Sharjah",
            Emirate::UmmAlQuwain => "Umm Al Quwain",
        }
    }
}

// where a search looks, and what it holds the things there to: each section has filters of its own. Only what the order
// won't bend on is one, as what a filter drops is never seen
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Sought {
    Motors(CarFilters),
    RentalCars(RentalCarFilters),
    PropertyForRent(HomeFilters),
    PropertyForSale(HomeFilters),
    Classifieds(GoodsFilters),
}

impl Sought {
    pub fn anything(section: Section) -> Self {
        match section {
            Section::Motors => Sought::Motors(CarFilters::any()),
            Section::RentalCars => Sought::RentalCars(RentalCarFilters::any()),
            Section::PropertyForRent => Sought::PropertyForRent(HomeFilters::any()),
            Section::PropertyForSale => Sought::PropertyForSale(HomeFilters::any()),
            Section::Classifieds => Sought::Classifieds(GoodsFilters::any()),
        }
    }

    pub fn section(&self) -> Section {
        match self {
            Sought::Motors(_) => Section::Motors,
            Sought::RentalCars(_) => Section::RentalCars,
            Sought::PropertyForRent(_) => Section::PropertyForRent,
            Sought::PropertyForSale(_) => Section::PropertyForSale,
            Sought::Classifieds(_) => Section::Classifieds,
        }
    }

    // the class of thing it is after, which words needn't name: Sedan or Hatchback
    fn class(&self) -> Option<String> {
        match self {
            Sought::Motors(car) => car.bodies().describe(),
            Sought::RentalCars(car) => car.bodies().describe(),
            Sought::PropertyForRent(home) | Sought::PropertyForSale(home) => {
                home.kinds().describe()
            }
            Sought::Classifieds(_) => None,
        }
    }

    // whether these filters alone leave most of the section in: a year does, and a number of bedrooms is a home one may want
    fn is_open(&self) -> bool {
        match self {
            Sought::Motors(car) => car.bodies().is_any(),
            Sought::RentalCars(car) => car.bodies().is_any(),
            Sought::PropertyForRent(home) | Sought::PropertyForSale(home) => {
                *home == HomeFilters::any()
            }
            Sought::Classifieds(_) => true,
        }
    }

    fn narrowing(&self) -> Vec<String> {
        match self {
            Sought::Motors(car) => car.describe(),
            Sought::RentalCars(car) => car.describe(),
            Sought::PropertyForRent(home) | Sought::PropertyForSale(home) => home.describe(),
            Sought::Classifieds(goods) => goods.describe(),
        }
    }
}

// one search on Dubizzle, as its own search box and filters run it: the words typed, the section and its filters, the
// most it may cost, and the emirate it is in, or the whole UAE
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Search {
    sought: Sought,
    words: String,
    max_price: Option<Aed>,
    emirate: Option<Emirate>,
}

impl Search {
    // words differing only in case or spacing are one search, so two orders asking alike share it
    pub fn new(
        section: Section,
        words: &str,
        max_price: Option<Aed>,
        emirate: Option<Emirate>,
    ) -> Self {
        Self {
            sought: Sought::anything(section),
            words: words.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase(),
            max_price,
            emirate,
        }
    }

    pub fn section(&self) -> Section {
        self.sought.section()
    }

    pub fn words(&self) -> &str {
        &self.words
    }

    pub fn sought(&self) -> &Sought {
        &self.sought
    }

    pub fn max_price(&self) -> Option<Aed> {
        self.max_price
    }

    pub fn emirate(&self) -> Option<Emirate> {
        self.emirate
    }

    pub fn with_sought(self, sought: Sought) -> Self {
        Self { sought, ..self }
    }

    // whether nothing tells what it looks for from the rest of its section: most filters only narrow it
    pub fn takes_all(&self) -> bool {
        self.words.is_empty() && self.sought.is_open()
    }

    pub fn with_max_price(self, max_price: Aed) -> Self {
        Self {
            max_price: Some(max_price),
            ..self
        }
    }

    // a market is of everything the search lists, whatever it costs
    pub fn without_max_price(self) -> Self {
        Self {
            max_price: None,
            ..self
        }
    }

    // Dubizzle filters by price, but a listing is checked again as it is read: one without a price is the
    // owner's to judge
    pub fn admits(&self, listing: &Listing) -> bool {
        match (self.max_price, listing.price()) {
            (Some(max_price), Some(price)) => price <= max_price,
            (Some(_), None) | (None, _) => true,
        }
    }

    // "toyota corolla" in Motors, from 2021, GCC Specs, up to 40,000 AED, in Dubai; any Sedan or Hatchback in Motors, anywhere in the UAE
    pub fn describe(&self) -> String {
        let sought = match (self.words.as_str(), self.sought.class()) {
            ("", None) => "anything".to_owned(),
            (words, None) => format!("\"{words}\""),
            ("", Some(class)) => format!("any {class}"),
            (words, Some(class)) => format!("\"{words}\" ({class})"),
        };
        let mut described = format!("{sought} in {}", self.section().name());

        for narrowed in self.sought.narrowing() {
            described.push_str(&format!(", {narrowed}"));
        }

        if let Some(max_price) = self.max_price {
            let written = self.section().written_price(max_price);

            described.push_str(&format!(", up to {written}"));
        }

        match self.emirate {
            Some(emirate) => described.push_str(&format!(", in {}", emirate.name())),
            None => described.push_str(", anywhere in the UAE"),
        }

        described
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filters::car::{Seller, Specs};
    use crate::filters::goods::{Age, Condition, Usage};
    use crate::filters::home::{Completion, Furnishing, HomeKind, Lister};
    use crate::filters::limits::{Bounds, Choices};
    use crate::filters::vehicle::{Body, Colour, Fuel, Seats, Transmission};
    use crate::listing::ListingId;

    #[test]
    fn words_said_alike_make_one_search() {
        let typed = Search::new(
            Section::Motors,
            "  Toyota   COROLLA ",
            Some(Aed::new(40000)),
            None,
        );
        let spoken = Search::new(
            Section::Motors,
            "toyota corolla",
            Some(Aed::new(40000)),
            None,
        );

        assert_eq!(typed, spoken);
        assert_eq!(typed.words(), "toyota corolla");
    }

    #[test]
    fn a_search_is_described_as_the_owner_would_say_it() {
        let in_dubai = Search::new(
            Section::Motors,
            "Toyota Corolla",
            Some(Aed::new(40000)),
            Some(Emirate::Dubai),
        );
        let anywhere = Search::new(Section::Classifieds, "corner sofa", None, None);
        let of_a_class = Search::new(Section::Motors, "", Some(Aed::new(40000)), None).with_sought(
            Sought::Motors(
                CarFilters::any().with_bodies(Choices::new(&[Body::Hatchback, Body::Sedan])),
            ),
        );
        let rented = Search::new(
            Section::RentalCars,
            "toyota corolla",
            Some(Aed::new(2500)),
            Some(Emirate::Dubai),
        );

        assert_eq!(
            in_dubai.describe(),
            "\"toyota corolla\" in Motors, up to 40,000 AED, in Dubai"
        );
        assert_eq!(
            anywhere.describe(),
            "\"corner sofa\" in Classifieds, anywhere in the UAE"
        );
        assert_eq!(
            of_a_class.describe(),
            "any Sedan or Hatchback in Motors, up to 40,000 AED, anywhere in the UAE"
        );
        assert_eq!(
            rented.describe(),
            "\"toyota corolla\" in Rental Cars, up to 2,500 AED a month, in Dubai"
        );
    }

    #[test]
    fn each_section_says_what_it_holds_things_to_in_its_own_terms() {
        let car = CarFilters::any()
            .with_years(Bounds::new(Some(2020), Some(2022)).unwrap())
            .with_kilometres(Bounds::new(None, Some(90000)).unwrap())
            .with_specs(Choices::new(&[Specs::Gcc]))
            .with_transmissions(Choices::new(&[Transmission::Automatic]))
            .with_fuels(Choices::new(&[Fuel::Petrol, Fuel::Hybrid]))
            .with_seats(Choices::new(&[Seats::Five]))
            .with_colours(Choices::new(&[Colour::White]))
            .with_sellers(Choices::new(&[Seller::Owner]));
        let rental_car = RentalCarFilters::any()
            .with_bodies(Choices::new(&[Body::Suv]))
            .with_years(Bounds::new(Some(2024), None).unwrap())
            .with_seats(Choices::new(&[Seats::Seven, Seats::Eight]));
        let home = HomeFilters::any()
            .with_kinds(Choices::new(&[HomeKind::Apartment]))
            .with_bedrooms(Bounds::new(Some(0), Some(1)).unwrap())
            .with_bathrooms(Bounds::new(Some(1), None).unwrap())
            .with_size(Bounds::new(Some(1000), None).unwrap())
            .with_furnishings(Choices::new(&[Furnishing::Furnished]))
            .with_completions(Choices::new(&[Completion::Ready]))
            .with_listers(Choices::new(&[Lister::Landlord]));
        let goods = GoodsFilters::any()
            .with_usages(Choices::new(&[Usage::Never, Usage::Once]))
            .with_ages(Choices::new(&[Age::BrandNew]))
            .with_conditions(Choices::new(&[Condition::Flawless]));

        let described = [
            ("toyota corolla", Sought::Motors(car)),
            ("", Sought::RentalCars(rental_car)),
            ("dubai marina", Sought::PropertyForSale(home)),
            ("corner sofa", Sought::Classifieds(goods)),
        ]
        .map(|(words, sought)| {
            Search::new(sought.section(), words, None, None).with_sought(sought).describe()
        });

        assert_eq!(
            described,
            [
                "\"toyota corolla\" in Motors, 2020 to 2022, up to 90,000 km, GCC Specs, Automatic Transmission, \
                 Petrol or Hybrid, 5 Seater, White, sold by Owner, anywhere in the UAE",
                "any SUV in Rental Cars, from 2024, 7 Seater or 8 Seater, anywhere in the UAE",
                "\"dubai marina\" (Apartment) in Property for Sale, studio to 1 bedroom, from 1 bathroom, from 1,000 \
                 sq ft, Furnished, Ready, listed by Landlord, anywhere in the UAE",
                "\"corner sofa\" in Classifieds, Never Used or Used Once, aged Brand New, Flawless condition, anywhere \
                 in the UAE",
            ]
        );
    }

    #[test]
    fn a_search_without_words_is_for_something_only_by_the_filters_that_name_a_thing() {
        let two_bedrooms = HomeFilters::any().with_bedrooms(Bounds::new(Some(2), Some(2)).unwrap());
        let recent = CarFilters::any().with_years(Bounds::new(Some(2020), None).unwrap());
        let unused = GoodsFilters::any().with_usages(Choices::new(&[Usage::Never]));

        let takes_all = [
            Sought::PropertyForRent(two_bedrooms),
            Sought::Motors(recent),
            Sought::Classifieds(unused),
        ]
        .map(|sought| {
            Search::new(sought.section(), "", None, None).with_sought(sought).takes_all()
        });

        assert_eq!(takes_all, [false, true, true]);
    }

    #[test]
    fn a_listing_priced_past_the_search_is_not_its_own() {
        let search = Search::new(Section::Motors, "corolla", Some(Aed::new(40000)), None);
        let listing = |price: Option<u64>| {
            Listing::new(
                ListingId::new("1"),
                "Toyota Corolla 2019",
                price.map(Aed::new),
                "https://uae.dubizzle.com/motors/1",
            )
        };

        let admitted = [Some(39000), Some(41000), None].map(|price| search.admits(&listing(price)));

        assert_eq!(admitted, [true, false, true]);
    }
}
