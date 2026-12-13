use scraper::{Html, Selector};
use serde::Deserialize;
use serde_json::Value;

use dubizzle_domain::listing::Aed;
use web::Mismatch;

const STATE: &str = "script#__NEXT_DATA__";

pub fn is_challenge(html: &str) -> bool {
    !is_block(html)
        && (html.contains("Pardon Our Interruption") || html.contains("id=\"main-iframe\""))
}

pub fn is_block(html: &str) -> bool {
    html.contains("Incapsula incident ID") || html.contains("Request unsuccessful")
}

pub fn state(html: &str, url: &str) -> Result<Value, Mismatch> {
    let page = Html::parse_document(html);
    let selector =
        Selector::parse(STATE).map_err(|error| Mismatch::new(url, format!("{STATE}: {error}")))?;

    let script =
        page.select(&selector).next().ok_or_else(|| Mismatch::new(url, "the page's state"))?;

    serde_json::from_str(&script.text().collect::<String>())
        .map_err(|error| Mismatch::new(url, format!("the page's state: {error}")))
}

pub fn action<'a>(state: &'a Value, name: &str) -> Option<&'a Value> {
    state
        .pointer("/props/pageProps/reduxWrapperActionsGIPP")?
        .as_array()?
        .iter()
        .find(|action| action["type"].as_str() == Some(name))
        .and_then(|action| action.get("payload"))
        .filter(|payload| !payload.is_null())
}

pub fn is_missing(state: &Value) -> bool {
    state.get("page").and_then(Value::as_str).is_some_and(|page| page.starts_with("/404"))
}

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

#[derive(Deserialize)]
#[serde(untagged)]
pub enum Money {
    Whole(u64),
    Text(String),
    Split { raw: Option<String> },
}

impl Money {
    pub fn dirhams(&self) -> Option<Aed> {
        let amount = match self {
            Money::Whole(amount) => *amount,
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

pub fn place_line(places: &[String]) -> Option<String> {
    let mut places = places.iter().skip(1);
    let city = places.next()?;
    let area = places.cloned().collect::<Vec<_>>().join(", ");

    Some(if area.is_empty() {
        city.clone()
    } else {
        format!("{area}, {city}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_real_page_carries_incapsulas_script_without_being_a_wall() {
        let page = r#"<html><head><script src="/_Incapsula_Resource?SWJIYLWA=1"></script></head>
                      <body><script id="__NEXT_DATA__" type="application/json">{}</script></body></html>"#;

        assert!(!is_challenge(page));
        assert!(!is_block(page));
    }

    #[test]
    fn the_interruption_page_is_a_challenge() {
        let page = r#"<html><body><h1>Pardon Our Interruption</h1></body></html>"#;

        assert!(is_challenge(page));
    }
}
