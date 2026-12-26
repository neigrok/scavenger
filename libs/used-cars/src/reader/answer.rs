use serde::Deserialize;
use used_cars_domain::ad::{Aed, Kilometres, Transmission, Year};
use used_cars_domain::catalogue::{BodySlug, CitySlug, MakeSlug, ModelSlug};
use used_cars_domain::query::{Alternative, Bounds, ModelChoice};
use used_cars_domain::reading::Reading;

use used_cars_actions::reader::ReaderError;

#[derive(Deserialize)]
struct Answer {
    outcome: String,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    alternatives: Vec<Proposed>,
    #[serde(default)]
    caveats: Vec<String>,
}

#[derive(Deserialize)]
struct Proposed {
    #[serde(default)]
    cities: Vec<String>,
    #[serde(default)]
    models: Vec<ProposedModel>,
    #[serde(default)]
    bodies: Vec<String>,
    year: ProposedBounds<i64>,
    km: ProposedBounds<i64>,
    price_aed: ProposedBounds<i64>,
    transmission: Option<String>,
}

#[derive(Deserialize)]
struct ProposedModel {
    make: String,
    model: Option<String>,
}

#[derive(Deserialize)]
struct ProposedBounds<T> {
    min: Option<T>,
    max: Option<T>,
}

pub fn parse(text: &str) -> Result<Reading, ReaderError> {
    let answer: Answer = serde_json::from_str(text).map_err(|error| ReaderError::Unusable {
        reason: format!("the answer is not the schema: {error}"),
    })?;

    match answer.outcome.as_str() {
        "unservable" => {
            let reason = answer.reason.ok_or_else(|| ReaderError::Unusable {
                reason: "an unservable reading without a reason".to_owned(),
            })?;

            Ok(Reading::unservable(reason))
        }
        "search" => {
            let alternatives =
                answer.alternatives.iter().map(alternative).collect::<Result<Vec<_>, _>>()?;

            Ok(Reading::search(alternatives, answer.caveats))
        }
        other => Err(ReaderError::Unusable {
            reason: format!("an outcome of {other}"),
        }),
    }
}

fn alternative(proposed: &Proposed) -> Result<Alternative, ReaderError> {
    let cities = proposed
        .cities
        .iter()
        .map(|city| slug(city, CitySlug::new))
        .collect::<Result<Vec<_>, _>>()?;

    let bodies = proposed
        .bodies
        .iter()
        .map(|body| slug(body, BodySlug::new))
        .collect::<Result<Vec<_>, _>>()?;

    let models = proposed
        .models
        .iter()
        .map(|model| {
            let make = slug(&model.make, MakeSlug::new)?;
            let written = match &model.model {
                Some(model) => Some(slug(model, ModelSlug::new)?),
                None => None,
            };

            Ok(ModelChoice::new(make, written))
        })
        .collect::<Result<Vec<_>, ReaderError>>()?;

    let transmission = match proposed.transmission.as_deref() {
        Some("automatic") => Some(Transmission::Automatic),
        Some("manual") => Some(Transmission::Manual),
        Some(other) => {
            return Err(ReaderError::Unusable {
                reason: format!("a transmission of {other}"),
            });
        }
        None => None,
    };

    let years = proposed.year.amounts();
    let kms = proposed.km.amounts();
    let prices = proposed.price_aed.amounts();

    Ok(Alternative::new(
        cities,
        models,
        bodies,
        Bounds::new(
            years.min.map(year).transpose()?,
            years.max.map(year).transpose()?,
        ),
        Bounds::new(
            kms.min.map(kilometres).transpose()?,
            kms.max.map(kilometres).transpose()?,
        ),
        Bounds::new(prices.min.map(Aed::new), prices.max.map(Aed::new)),
        transmission,
    ))
}

fn year(value: i64) -> Result<Year, ReaderError> {
    u16::try_from(value).map(Year::new).map_err(|_| ReaderError::Unusable {
        reason: format!("a year of {value}"),
    })
}

fn kilometres(value: i64) -> Result<Kilometres, ReaderError> {
    u32::try_from(value).map(Kilometres::new).map_err(|_| ReaderError::Unusable {
        reason: format!("a mileage of {value}"),
    })
}

struct Amounts<T> {
    min: Option<T>,
    max: Option<T>,
}

impl ProposedBounds<i64> {
    fn amounts(&self) -> Amounts<i64> {
        Amounts {
            min: self.min,
            max: self.max,
        }
    }
}

fn slug<T>(
    written: &str,
    parser: fn(&str) -> Result<T, used_cars_domain::catalogue::SlugError>,
) -> Result<T, ReaderError> {
    parser(written).map_err(|error| ReaderError::Unusable {
        reason: error.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::testing_catalogue::catalogue;

    const EXAMPLE: &str = r#"
    {
      "outcome": "search",
      "reason": null,
      "alternatives": [
        {
          "cities": ["dubai"],
          "models": [{ "make": "toyota", "model": "camry" }],
          "bodies": [],
          "year": { "min": 2020, "max": 2020 },
          "km": { "min": null, "max": null },
          "price_aed": { "min": null, "max": 55000 },
          "transmission": null
        },
        {
          "cities": [],
          "models": [{ "make": "chevrolet", "model": "tahoe" }],
          "bodies": [],
          "year": { "min": 2018, "max": null },
          "km": { "min": null, "max": null },
          "price_aed": { "min": null, "max": 90000 },
          "transmission": null
        }
      ],
      "caveats": ["ceramic coating"]
    }"#;

    #[test]
    fn an_order_is_read_as_alternatives_in_the_sites_own_slugs() {
        let reading = parse(EXAMPLE).unwrap();

        let Reading::Search {
            alternatives,
            caveats,
        } = reading
        else {
            panic!("expected a search");
        };

        assert_eq!(caveats, ["ceramic coating"]);
        assert_eq!(alternatives.len(), 2);
        assert_eq!(alternatives[0].cities()[0].as_str(), "dubai");
        assert_eq!(
            alternatives[0].models()[0].model().map(ModelSlug::as_str),
            Some("camry")
        );
        assert_eq!(
            alternatives[1].year().min().map(|year| year.value()),
            Some(2018)
        );
        assert_eq!(
            alternatives[1].price().max().map(|price| price.amount()),
            Some(90000)
        );
    }

    #[test]
    fn an_unservable_reading_keeps_its_reason() {
        let reading = parse(
            r#"{ "outcome": "unservable", "reason": "the order wants a rental", "alternatives": [], "caveats": [] }"#,
        )
        .unwrap();

        assert_eq!(
            reading,
            Reading::unservable("the order wants a rental".to_owned())
        );
    }

    #[test]
    fn a_city_that_is_not_even_a_slug_is_unusable() {
        let answered = EXAMPLE.replace("\"dubai\"", "\"Abu Dhabi\"");

        assert!(matches!(
            parse(&answered),
            Err(ReaderError::Unusable { .. })
        ));
    }

    #[test]
    fn a_transmission_carswitch_does_not_use_is_unusable() {
        let answered = EXAMPLE.replace("\"transmission\": null", "\"transmission\": \"cvt\"");

        assert!(matches!(
            parse(&answered),
            Err(ReaderError::Unusable { .. })
        ));
    }

    #[test]
    fn the_catalogue_names_the_slugs_the_answer_must_use() {
        let schema = crate::reader::answer_schema(&catalogue());
        let cities =
            &schema["properties"]["alternatives"]["items"]["properties"]["cities"]["items"]["enum"];

        assert!(cities.as_array().unwrap().iter().any(|city| city == "dubai"));
    }
}
