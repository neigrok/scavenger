use order_content::offer::OfferValue;
use serde::Deserialize;
use serde_json::Value;

use crate::domain::item::Telling;

// what an order asks in numbers and doesn't bend on. Some sources can't search by a year or a mileage and bring all they
// have, so what an ad lists is held against it here
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Conditions {
    conditions: Vec<Condition>,
    // the most to pay, and in what
    budget: Option<(f64, String)>,
}

#[derive(Clone, Debug, PartialEq)]
enum Condition {
    AtLeast { name: String, number: f64 },
    AtMost { name: String, number: f64 },
}

#[derive(Default, Deserialize)]
struct ContentDocument {
    #[serde(default)]
    constraints: Vec<ConstraintDocument>,
    budget: Option<BudgetDocument>,
}

#[derive(Deserialize)]
struct ConstraintDocument {
    key: String,
    op: String,
    value: Value,
    hard: Option<bool>,
}

#[derive(Deserialize)]
struct BudgetDocument {
    amount: String,
    currency: String,
}

impl Conditions {
    pub fn new(content: &str) -> Self {
        let content = serde_json::from_str::<ContentDocument>(content).unwrap_or_default();
        let hard = content.constraints.into_iter().filter(|asked| asked.hard != Some(false));
        let conditions = hard.filter_map(|asked| {
            let number = asked.value.as_f64()?;
            let name = asked.key;

            match asked.op.as_str() {
                "gte" => Some(Condition::AtLeast { name, number }),
                "lte" => Some(Condition::AtMost { name, number }),
                _ => None,
            }
        });
        let budget = content
            .budget
            .and_then(|budget| Some((budget.amount.parse::<f64>().ok()?, budget.currency)));

        Self {
            conditions: conditions.collect(),
            budget,
        }
    }

    // what of an ad breaks them, by its own listing. What it doesn't say breaks nothing
    pub fn broken_by(&self, told: &Telling) -> Vec<String> {
        let listed = |name: &str| match told.listed().attributes().get(name) {
            Some(OfferValue::Number(number)) => number.as_f64(),
            Some(OfferValue::Flag(_) | OfferValue::Text(_)) | None => None,
        };
        let broken = self.conditions.iter().filter_map(|condition| match condition {
            Condition::AtLeast { name, number } => {
                let is = listed(name).filter(|is| is < number)?;

                Some(format!("{name} {is} is under {number}"))
            }
            Condition::AtMost { name, number } => {
                let is = listed(name).filter(|is| is > number)?;

                Some(format!("{name} {is} is over {number}"))
            }
        });
        let too_dear = self.budget.iter().filter_map(|(most, currency)| {
            let price = told.price().filter(|price| price.currency() == currency)?;
            let is = price.amount().parse::<f64>().ok().filter(|is| is > most)?;

            Some(format!("price {is} is over {most}"))
        });

        broken.chain(too_dear).collect()
    }
}

#[cfg(test)]
mod tests {
    use counterparty::placing::ids::OrderId;
    use order_content::offer::{OfferPrice, OfferSheet};
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;
    use crate::domain::numbers::TellingNumber;

    #[test]
    fn an_ad_breaks_only_the_hard_conditions_its_own_listing_denies() {
        let conditions = Conditions::new(
            r#"{"answer":"items","want":"Bicycle","budget":{"amount":"500","currency":"AED"},"constraints":[
                {"key":"year","op":"gte","value":2020},
                {"key":"km","op":"lte","value":1000},
                {"key":"gears","op":"gte","value":7,"hard":false},
                {"key":"colour","op":"eq","value":"red"}]}"#,
        );
        let told = |sheet: OfferSheet| {
            Telling::stored(
                TellingNumber::new(1),
                OrderId::new(Uuid::from_u128(1)),
                1,
                datetime!(2026-01-01 10:00 UTC),
                "Bicycle".to_owned(),
                None,
                sheet,
            )
        };

        let unlike = OfferSheet::new(Some(OfferPrice::new("600", "AED")))
            .with_number("year", Some(2010.0))
            .with_number("km", Some(5000.0))
            .with_number("gears", Some(1.0))
            .with_text("colour", Some("blue"));
        let fitting = OfferSheet::new(Some(OfferPrice::new("500", "AED")))
            .with_number("year", Some(2020.0))
            .with_number("km", Some(1000.0));
        let silent = OfferSheet::new(None);
        let elsewhere = OfferSheet::new(Some(OfferPrice::new("600", "USD")));

        assert_eq!(
            [unlike, fitting, silent, elsewhere].map(|sheet| conditions.broken_by(&told(sheet))),
            [
                vec![
                    "year 2010 is under 2020".to_owned(),
                    "km 5000 is over 1000".to_owned(),
                    "price 600 is over 500".to_owned(),
                ],
                vec![],
                vec![],
                vec![],
            ]
        );
    }
}
