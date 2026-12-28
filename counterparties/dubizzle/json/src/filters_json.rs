use dubizzle_domain::filters::car::CarFilters;
use dubizzle_domain::filters::goods::GoodsFilters;
use dubizzle_domain::filters::home::HomeFilters;
use dubizzle_domain::filters::limits::{Bounds, Choices, Figure, FilterError};
use dubizzle_domain::filters::rental_car::RentalCarFilters;
use serde::{Deserialize, Serialize};

// each section's filters, by the names Dubizzle lists: nothing said is nothing held to

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CarJson {
    bodies: Vec<String>,
    year_min: Option<u32>,
    year_max: Option<u32>,
    km_min: Option<u32>,
    km_max: Option<u32>,
    specs: Vec<String>,
    transmissions: Vec<String>,
    fuels: Vec<String>,
    seats: Vec<String>,
    colours: Vec<String>,
    sellers: Vec<String>,
}

impl From<&CarFilters> for CarJson {
    fn from(filters: &CarFilters) -> Self {
        Self {
            bodies: filters.bodies().names(),
            year_min: filters.years().min().map(Figure::value),
            year_max: filters.years().max().map(Figure::value),
            km_min: filters.kilometres().min().map(Figure::value),
            km_max: filters.kilometres().max().map(Figure::value),
            specs: filters.specs().names(),
            transmissions: filters.transmissions().names(),
            fuels: filters.fuels().names(),
            seats: filters.seats().names(),
            colours: filters.colours().names(),
            sellers: filters.sellers().names(),
        }
    }
}

impl CarJson {
    pub fn into_filters(self) -> Result<CarFilters, FilterError> {
        let filters = CarFilters::any()
            .with_bodies(Choices::named(&self.bodies)?)
            .with_years(Bounds::new(self.year_min, self.year_max)?)
            .with_kilometres(Bounds::new(self.km_min, self.km_max)?)
            .with_specs(Choices::named(&self.specs)?)
            .with_transmissions(Choices::named(&self.transmissions)?)
            .with_fuels(Choices::named(&self.fuels)?)
            .with_seats(Choices::named(&self.seats)?)
            .with_colours(Choices::named(&self.colours)?)
            .with_sellers(Choices::named(&self.sellers)?);

        Ok(filters)
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RentalCarJson {
    bodies: Vec<String>,
    year_min: Option<u32>,
    year_max: Option<u32>,
    transmissions: Vec<String>,
    fuels: Vec<String>,
    seats: Vec<String>,
    colours: Vec<String>,
}

impl From<&RentalCarFilters> for RentalCarJson {
    fn from(filters: &RentalCarFilters) -> Self {
        Self {
            bodies: filters.bodies().names(),
            year_min: filters.years().min().map(Figure::value),
            year_max: filters.years().max().map(Figure::value),
            transmissions: filters.transmissions().names(),
            fuels: filters.fuels().names(),
            seats: filters.seats().names(),
            colours: filters.colours().names(),
        }
    }
}

impl RentalCarJson {
    pub fn into_filters(self) -> Result<RentalCarFilters, FilterError> {
        let filters = RentalCarFilters::any()
            .with_bodies(Choices::named(&self.bodies)?)
            .with_years(Bounds::new(self.year_min, self.year_max)?)
            .with_transmissions(Choices::named(&self.transmissions)?)
            .with_fuels(Choices::named(&self.fuels)?)
            .with_seats(Choices::named(&self.seats)?)
            .with_colours(Choices::named(&self.colours)?);

        Ok(filters)
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HomeJson {
    kinds: Vec<String>,
    bedrooms_min: Option<u32>,
    bedrooms_max: Option<u32>,
    bathrooms_min: Option<u32>,
    bathrooms_max: Option<u32>,
    size_sqft_min: Option<u32>,
    size_sqft_max: Option<u32>,
    furnishings: Vec<String>,
    completions: Vec<String>,
    listers: Vec<String>,
}

impl From<&HomeFilters> for HomeJson {
    fn from(filters: &HomeFilters) -> Self {
        Self {
            kinds: filters.kinds().names(),
            bedrooms_min: filters.bedrooms().min().map(Figure::value),
            bedrooms_max: filters.bedrooms().max().map(Figure::value),
            bathrooms_min: filters.bathrooms().min().map(Figure::value),
            bathrooms_max: filters.bathrooms().max().map(Figure::value),
            size_sqft_min: filters.size().min().map(Figure::value),
            size_sqft_max: filters.size().max().map(Figure::value),
            furnishings: filters.furnishings().names(),
            completions: filters.completions().names(),
            listers: filters.listers().names(),
        }
    }
}

impl HomeJson {
    pub fn into_filters(self) -> Result<HomeFilters, FilterError> {
        let filters = HomeFilters::any()
            .with_kinds(Choices::named(&self.kinds)?)
            .with_bedrooms(Bounds::new(self.bedrooms_min, self.bedrooms_max)?)
            .with_bathrooms(Bounds::new(self.bathrooms_min, self.bathrooms_max)?)
            .with_size(Bounds::new(self.size_sqft_min, self.size_sqft_max)?)
            .with_furnishings(Choices::named(&self.furnishings)?)
            .with_completions(Choices::named(&self.completions)?)
            .with_listers(Choices::named(&self.listers)?);

        Ok(filters)
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GoodsJson {
    usages: Vec<String>,
    ages: Vec<String>,
    conditions: Vec<String>,
}

impl From<&GoodsFilters> for GoodsJson {
    fn from(filters: &GoodsFilters) -> Self {
        Self {
            usages: filters.usages().names(),
            ages: filters.ages().names(),
            conditions: filters.conditions().names(),
        }
    }
}

impl GoodsJson {
    pub fn into_filters(self) -> Result<GoodsFilters, FilterError> {
        let filters = GoodsFilters::any()
            .with_usages(Choices::named(&self.usages)?)
            .with_ages(Choices::named(&self.ages)?)
            .with_conditions(Choices::named(&self.conditions)?);

        Ok(filters)
    }
}
