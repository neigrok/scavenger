use std::collections::BTreeSet;

use dubizzle_actions::reader::ReaderError;
use dubizzle_domain::listing::Aed;
use dubizzle_domain::reading::OrderReading;
use dubizzle_domain::search::{Body, Emirate, Search, Section};
use serde::Deserialize;

// the model's answer, as the schema asks for it
#[derive(Deserialize)]
pub struct Answered {
    outcome: String,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    searches: Vec<Proposed>,
    #[serde(default)]
    caveats: Vec<String>,
}

#[derive(Deserialize)]
struct Proposed {
    section: String,
    words: String,
    #[serde(default)]
    bodies: Vec<String>,
    max_price_aed: Option<u64>,
    emirate: Option<String>,
}

impl Answered {
    pub fn into_reading(self) -> Result<OrderReading, ReaderError> {
        let unusable = |reason: String| ReaderError::Unusable { reason };

        match self.outcome.as_str() {
            "unservable" => {
                let reason = self
                    .reason
                    .ok_or_else(|| unusable("an unservable reading without a reason".to_owned()))?;

                Ok(OrderReading::Unservable { reason })
            }
            "search" => {
                let mut searches = Vec::new();

                for proposed in self.searches {
                    let section = Section::parse(&proposed.section).ok_or_else(|| {
                        unusable(format!("a search in the section \"{}\"", proposed.section))
                    })?;
                    let emirate = match proposed.emirate {
                        Some(slug) => Some(Emirate::parse(&slug).ok_or_else(|| {
                            unusable(format!("a search in the emirate \"{slug}\""))
                        })?),
                        None => None,
                    };

                    let bodies = proposed.bodies.iter().map(|name| {
                        Body::parse(name).ok_or_else(|| unusable(format!("a body of \"{name}\"")))
                    });
                    let bodies = bodies.collect::<Result<BTreeSet<_>, _>>()?;
                    if section != Section::Motors && !bodies.is_empty() {
                        return Err(unusable(format!(
                            "a car's body in the section \"{}\"",
                            proposed.section
                        )));
                    }

                    let search = Search::new(
                        section,
                        &proposed.words,
                        proposed.max_price_aed.map(Aed::new),
                        emirate,
                    );
                    searches.push(search.with_bodies(bodies));
                }

                Ok(OrderReading::Search {
                    searches,
                    caveats: self.caveats,
                })
            }
            other => Err(unusable(format!("an outcome of \"{other}\""))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_reads_as_the_searches_it_proposes() {
        let text = r#"{
            "outcome": "search",
            "reason": null,
            "searches": [
                {"section": "motors", "words": "Toyota Corolla", "max_price_aed": 40000, "emirate": "dubai"},
                {"section": "motors", "words": "", "bodies": ["Sedan"], "max_price_aed": 40000, "emirate": null}
            ],
            "caveats": ["the service history"]
        }"#;

        let reading = serde_json::from_str::<Answered>(text).unwrap().into_reading().unwrap();

        assert_eq!(
            reading,
            OrderReading::Search {
                searches: vec![
                    Search::new(
                        Section::Motors,
                        "toyota corolla",
                        Some(Aed::new(40000)),
                        Some(Emirate::Dubai)
                    ),
                    Search::new(Section::Motors, "", Some(Aed::new(40000)), None)
                        .with_bodies(BTreeSet::from([Body::Sedan])),
                ],
                caveats: vec!["the service history".to_owned()],
            }
        );
    }

    #[test]
    fn a_section_dubizzle_has_not_is_unusable() {
        let text = r#"{"outcome": "search", "reason": null, "searches": [
            {"section": "jobs", "words": "driver", "max_price_aed": null, "emirate": null}
        ], "caveats": []}"#;

        let error = serde_json::from_str::<Answered>(text).unwrap().into_reading().unwrap_err();

        assert_eq!(
            error,
            ReaderError::Unusable {
                reason: "a search in the section \"jobs\"".to_owned()
            }
        );
    }
}
