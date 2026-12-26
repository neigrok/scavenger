use serde::{Deserialize, Serialize};
use used_cars_domain::ad::{Aed, Kilometres, Transmission, Year};
use used_cars_domain::catalogue::{BodySlug, CitySlug, MakeSlug, ModelSlug};
use used_cars_domain::query::{Alternative, Bounds, CarQuery, ModelChoice};

#[derive(Serialize, Deserialize)]
pub struct Query {
    alternatives: Vec<Stored>,
}

impl Query {
    pub fn of(query: &CarQuery) -> Self {
        Self {
            alternatives: query.alternatives().iter().map(Stored::of).collect(),
        }
    }

    pub fn into_query(self) -> Result<CarQuery, String> {
        self.alternatives
            .into_iter()
            .map(Stored::into_alternative)
            .collect::<Result<Vec<_>, _>>()
            .map(CarQuery::new)
    }
}

#[derive(Serialize, Deserialize)]
struct Stored {
    cities: Vec<String>,
    models: Vec<StoredModel>,
    bodies: Vec<String>,
    year: StoredBounds<i64>,
    km: StoredBounds<i64>,
    price: StoredBounds<i64>,
    transmission: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct StoredModel {
    make: String,
    model: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct StoredBounds<T> {
    min: Option<T>,
    max: Option<T>,
}

impl Stored {
    fn of(alternative: &Alternative) -> Self {
        Self {
            cities: alternative.cities().iter().map(|city| city.as_str().to_owned()).collect(),
            models: alternative
                .models()
                .iter()
                .map(|choice| StoredModel {
                    make: choice.make().as_str().to_owned(),
                    model: choice.model().map(|model| model.as_str().to_owned()),
                })
                .collect(),
            bodies: alternative.bodies().iter().map(|body| body.as_str().to_owned()).collect(),
            year: StoredBounds {
                min: alternative.year().min().map(|year| i64::from(year.value())),
                max: alternative.year().max().map(|year| i64::from(year.value())),
            },
            km: StoredBounds {
                min: alternative.km().min().map(|km| i64::from(km.value())),
                max: alternative.km().max().map(|km| i64::from(km.value())),
            },
            price: StoredBounds {
                min: alternative.price().min().map(|price| price.amount()),
                max: alternative.price().max().map(|price| price.amount()),
            },
            transmission: alternative.transmission().map(|gear| gear.named().to_owned()),
        }
    }

    fn into_alternative(self) -> Result<Alternative, String> {
        let cities = self
            .cities
            .iter()
            .map(|city| CitySlug::new(city).map_err(|error| error.to_string()))
            .collect::<Result<Vec<_>, _>>()?;

        let bodies = self
            .bodies
            .iter()
            .map(|body| BodySlug::new(body).map_err(|error| error.to_string()))
            .collect::<Result<Vec<_>, _>>()?;

        let models = self
            .models
            .iter()
            .map(|choice| {
                let make = MakeSlug::new(&choice.make).map_err(|error| error.to_string())?;
                let model = match &choice.model {
                    Some(model) => Some(ModelSlug::new(model).map_err(|error| error.to_string())?),
                    None => None,
                };

                Ok(ModelChoice::new(make, model))
            })
            .collect::<Result<Vec<_>, String>>()?;

        let transmission = match self.transmission.as_deref() {
            Some("automatic") => Some(Transmission::Automatic),
            Some("manual") => Some(Transmission::Manual),
            Some(other) => return Err(format!("a transmission of {other}")),
            None => None,
        };

        Ok(Alternative::new(
            cities,
            models,
            bodies,
            Bounds::new(
                self.year.min.map(|year| Year::new(year as u16)),
                self.year.max.map(|year| Year::new(year as u16)),
            ),
            Bounds::new(
                self.km.min.map(|km| Kilometres::new(km as u32)),
                self.km.max.map(|km| Kilometres::new(km as u32)),
            ),
            Bounds::new(self.price.min.map(Aed::new), self.price.max.map(Aed::new)),
            transmission,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_query_comes_back_the_way_it_was_kept() {
        let query = CarQuery::new(vec![Alternative::new(
            vec![CitySlug::new("dubai").unwrap()],
            vec![ModelChoice::new(
                MakeSlug::new("toyota").unwrap(),
                Some(ModelSlug::new("camry").unwrap()),
            )],
            vec![BodySlug::new("suv").unwrap()],
            Bounds::new(Some(Year::new(2018)), None),
            Bounds::new(None, Some(Kilometres::new(60000))),
            Bounds::new(None, Some(Aed::new(55000))),
            Some(Transmission::Automatic),
        )]);

        let kept = serde_json::to_string(&Query::of(&query)).unwrap();
        let back = serde_json::from_str::<Query>(&kept).unwrap().into_query().unwrap();

        assert_eq!(back, query);
    }
}
