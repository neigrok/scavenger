use dubizzle_actions::reader::ReaderError;
use dubizzle_domain::reading::OrderReading;
use dubizzle_json::SearchJson;
use serde::Deserialize;

// the model's answer, as the schema asks for it
#[derive(Deserialize)]
pub struct Answered {
    outcome: String,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    searches: Vec<SearchJson>,
    #[serde(default)]
    caveats: Vec<String>,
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
                let searches = self.searches.into_iter().map(SearchJson::into_search);
                let searches = searches.collect::<Result<Vec<_>, _>>();

                Ok(OrderReading::Search {
                    searches: searches.map_err(|error| unusable(error.to_string()))?,
                    caveats: self.caveats,
                })
            }
            other => Err(unusable(format!("an outcome of \"{other}\""))),
        }
    }
}

#[cfg(test)]
mod tests {
    use dubizzle_domain::filters::car::{CarFilters, Specs};
    use dubizzle_domain::filters::goods::{GoodsFilters, Usage};
    use dubizzle_domain::filters::limits::{Bounds, Choices};
    use dubizzle_domain::listing::Aed;
    use dubizzle_domain::search::{Emirate, Search, Section, Sought};

    use super::*;

    #[test]
    fn an_answer_reads_as_the_searches_it_proposes_each_with_its_sections_filters() {
        let text = r#"{
            "outcome": "search",
            "reason": null,
            "searches": [
                {"section": "motors", "words": "Toyota Corolla", "year_min": 2021, "year_max": null,
                 "specs": ["GCC Specs"], "max_price_aed": 40000, "emirate": "dubai"},
                {"section": "classifieds", "words": "corner sofa", "usages": ["Never Used"], "max_price_aed": null,
                 "emirate": null}
            ],
            "caveats": ["the service history"]
        }"#;

        let reading = serde_json::from_str::<Answered>(text).unwrap().into_reading().unwrap();

        let corolla = Search::new(
            Section::Motors,
            "toyota corolla",
            Some(Aed::new(40000)),
            Some(Emirate::Dubai),
        );
        let sofa = Search::new(Section::Classifieds, "corner sofa", None, None);
        assert_eq!(
            reading,
            OrderReading::Search {
                searches: vec![
                    corolla.with_sought(Sought::Motors(
                        CarFilters::any()
                            .with_years(Bounds::new(Some(2021), None).unwrap())
                            .with_specs(Choices::new(&[Specs::Gcc]))
                    )),
                    sofa.with_sought(Sought::Classifieds(
                        GoodsFilters::any().with_usages(Choices::new(&[Usage::Never]))
                    )),
                ],
                caveats: vec!["the service history".to_owned()],
            }
        );
    }

    #[test]
    fn a_filter_nothing_fits_is_unusable() {
        let text = r#"{"outcome": "search", "reason": null, "searches": [
            {"section": "property-for-rent", "words": "", "bedrooms_min": 3, "bedrooms_max": 2, "max_price_aed": null,
             "emirate": null}
        ], "caveats": []}"#;

        let error = serde_json::from_str::<Answered>(text).unwrap().into_reading().unwrap_err();

        assert_eq!(
            error,
            ReaderError::Unusable {
                reason: "a search by the bedrooms from 3 to 2, which nothing fits".to_owned()
            }
        );
    }
}
