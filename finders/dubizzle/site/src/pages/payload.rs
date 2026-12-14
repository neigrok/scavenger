use serde::Deserialize;
use serde_json::Value;
use web::Mismatch;
use web::client::Response;

use dubizzle_domain::listing::Aed;

#[derive(Deserialize)]
pub struct Localized {
    pub en: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub enum Text {
    Plain(String),
    Localized(Localized),
}

impl Text {
    pub fn english(&self) -> &str {
        match self {
            Text::Plain(text) => text,
            Text::Localized(localized) => &localized.en,
        }
    }
}

// what a listing asks for, unless its seller hides the price
#[derive(Deserialize)]
pub struct Asking {
    #[serde(default)]
    price: Option<Money>,
    #[serde(default)]
    is_price_hidden: bool,
}

impl Asking {
    pub fn dirhams(&self) -> Option<Aed> {
        if self.is_price_hidden {
            return None;
        }

        self.price.as_ref().and_then(Money::dirhams)
    }
}

// the time a rental car's rate is for, as Dubizzle names it
#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RentalPeriod {
    Daily,
    Weekly,
    Monthly,
    #[serde(other)]
    Other,
}

// an amount as Dubizzle writes it, in one of its several shapes
#[derive(Deserialize)]
#[serde(untagged)]
pub enum Money {
    Whole(u64),
    Fraction(f64),
    Text(String),
    Split { raw: Option<String> },
}

impl Money {
    pub fn dirhams(&self) -> Option<Aed> {
        let amount = match self {
            Money::Whole(amount) => *amount,
            Money::Fraction(amount) if amount.is_finite() && *amount >= 0.0 => *amount as u64,
            Money::Fraction(_) => return None,
            Money::Text(text) => whole(text)?,
            Money::Split { raw } => whole(raw.as_deref()?)?,
        };

        Some(Aed::new(amount))
    }
}

fn whole(amount: &str) -> Option<u64> {
    let digits = amount.replace(',', "");
    let whole = digits.split_once('.').map(|(whole, _)| whole).unwrap_or(&digits);

    whole.parse().ok()
}

pub fn english(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Object(map) => map.get("en").and_then(english),
        Value::Null | Value::Array(_) => None,
    }
}

pub fn json(response: &Response, url: &str) -> Result<Value, Mismatch> {
    serde_json::from_slice(response.body())
        .map_err(|error| Mismatch::new(url, format!("its answer: {error}")))
}

#[derive(Deserialize)]
pub struct Places {
    #[serde(default)]
    pub en: Vec<String>,
}

#[derive(Deserialize)]
pub struct City {
    pub name: Localized,
}

#[derive(Deserialize)]
pub struct Neighborhoods {
    pub name: Places,
}

pub fn place_line(places: &[String]) -> Option<String> {
    let mut places = places.iter().skip(1);
    let city = places.next()?;
    let area = places.cloned().collect::<Vec<_>>().join(", ");

    if area.is_empty() {
        return Some(city.clone());
    }

    Some(format!("{area}, {city}"))
}

pub fn city_line(city: &City, areas: Option<&Neighborhoods>) -> String {
    let area = areas.and_then(|areas| areas.name.en.first());

    match area {
        Some(area) => format!("{area}, {}", city.name.en),
        None => city.name.en.clone(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn dubizzles_prices_read_as_whole_dirhams_unless_hidden() {
        let asked = [
            json!({"price": 19500}),
            json!({"price": 16999.0}),
            json!({"price": "7,400.00"}),
            json!({"price": {"raw": "750.00", "formatted": "750", "currency": "AED"}}),
            json!({"price": 900, "is_price_hidden": true}),
            json!({}),
        ];

        let amounts = asked
            .into_iter()
            .map(|asked| serde_json::from_value::<Asking>(asked).unwrap())
            .map(|asking| asking.dirhams().map(Aed::value))
            .collect::<Vec<_>>();

        assert_eq!(
            amounts,
            [Some(19500), Some(16999), Some(7400), Some(750), None, None]
        );
    }
}
