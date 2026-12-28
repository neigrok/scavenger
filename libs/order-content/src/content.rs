use serde::Serialize;

use crate::terms::{ContentError, TermsIn};

// an order's content whole, one of the kinds docs/order-content.md tells apart by their `answer`
pub enum OrderContent {
    // a finding for each thing that fits
    Items(TermsIn),
    // what all such things are offered for (docs/market-orders.md)
    Market(TermsIn),
    // what is said of a thing, by whom and where (docs/report-orders.md)
    Report {
        about: String,
        questions: Vec<String>,
    },
}

#[derive(Serialize)]
struct TermsOut<'a> {
    answer: &'static str,
    #[serde(flatten)]
    terms: &'a TermsIn,
}

#[derive(Serialize)]
struct ReportOut<'a> {
    answer: &'static str,
    want: &'a str,
    extra: QuestionsOut<'a>,
}

#[derive(Serialize)]
struct QuestionsOut<'a> {
    questions: &'a [String],
}

impl OrderContent {
    pub fn answer(&self) -> &'static str {
        match self {
            OrderContent::Items(_) => "items",
            OrderContent::Market(_) => "market",
            OrderContent::Report { .. } => "report",
        }
    }

    pub fn want(&self) -> &str {
        match self {
            OrderContent::Items(terms) | OrderContent::Market(terms) => terms.want(),
            OrderContent::Report { about, .. } => about,
        }
    }

    pub fn json(&self) -> Result<String, ContentError> {
        let answer = self.answer();

        match self {
            OrderContent::Items(terms) | OrderContent::Market(terms) => {
                terms.refuse_wordy()?;

                Ok(serde_json::to_string(&TermsOut { answer, terms })?)
            }
            OrderContent::Report { about, questions } => Ok(serde_json::to_string(&ReportOut {
                answer,
                want: about,
                extra: QuestionsOut { questions },
            })?),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::terms::{BudgetIn, ConstraintIn, OpIn};

    #[test]
    fn each_kind_says_what_it_is_answered_with_before_its_terms() {
        let bicycle = || {
            TermsIn::new("Red bicycle")
                .with_location(Some("Dubai"))
                .with_constraint(ConstraintIn::new("year", OpIn::Gte, json!(2020)))
        };
        let contents = [
            OrderContent::Items(bicycle().with_budget(Some(BudgetIn::new("500", "AED")))),
            OrderContent::Market(bicycle()),
            OrderContent::Report {
                about: "Red bicycle".to_owned(),
                questions: vec!["Does it rust?".to_owned()],
            },
        ];

        let written = contents.map(|content| content.json().unwrap());

        assert_eq!(
            written,
            [
                concat!(
                    r#"{"answer":"items","want":"Red bicycle","location":"Dubai","#,
                    r#""budget":{"amount":"500","currency":"AED"},"#,
                    r#""constraints":[{"key":"year","op":"gte","value":2020}]}"#,
                ),
                concat!(
                    r#"{"answer":"market","want":"Red bicycle","location":"Dubai","#,
                    r#""constraints":[{"key":"year","op":"gte","value":2020}]}"#,
                ),
                r#"{"answer":"report","want":"Red bicycle","extra":{"questions":["Does it rust?"]}}"#,
            ]
        );
    }
}
