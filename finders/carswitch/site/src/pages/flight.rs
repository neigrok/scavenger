use std::collections::BTreeMap;

use carswitch_domain::ad::ListingId;
use scraper::Html;
use serde_json::Value;

use crate::Mismatch;
use crate::pages::document::scripts;

pub struct Rows {
    rows: BTreeMap<String, Value>,
}

impl Rows {
    pub fn read(page: &Html, url: &str) -> Result<Self, Mismatch> {
        let mut stream = String::new();

        for script in scripts(page, url)? {
            for chunk in pushed(&script) {
                stream.push_str(&chunk);
            }
        }

        Ok(Self {
            rows: rows(&stream),
        })
    }

    pub fn container(&self, listing: ListingId) -> Option<Value> {
        self.resolved().find_map(|value| container(&value, listing))
    }

    pub fn labelled(&self, key: &str) -> BTreeMap<String, String> {
        let Some(Value::Object(found)) = self.resolved().find_map(|value| labelled(&value, key))
        else {
            return BTreeMap::new();
        };

        found
            .into_iter()
            .filter_map(|(slug, name)| name.as_str().map(|name| (slug, name.to_owned())))
            .collect()
    }

    fn resolved(&self) -> impl Iterator<Item = Value> + '_ {
        self.rows.values().map(|value| resolve(&self.rows, value, 64))
    }
}

fn pushed(script: &str) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut rest = script;

    while let Some(at) = rest.find("self.__next_f.push(") {
        let body = &rest[at + "self.__next_f.push(".len()..];

        if let Some(Ok(Value::Array(items))) =
            serde_json::Deserializer::from_str(body).into_iter::<Value>().next()
            && let Some(Value::String(text)) = items.get(1)
        {
            chunks.push(text.clone());
        }

        rest = body;
    }

    chunks
}

fn rows(stream: &str) -> BTreeMap<String, Value> {
    let mut rows = BTreeMap::new();
    let mut rest = stream;

    while let Some((name, tail)) = rest.split_once(':') {
        let Some(first) = tail.chars().next() else {
            break;
        };

        if first == 'T' {
            let Some((length, text)) = tail[1..].split_once(',') else {
                break;
            };

            let Ok(length) = usize::from_str_radix(length, 16) else {
                break;
            };

            let Some(value) = text.get(..length) else {
                break;
            };

            rows.insert(name.to_owned(), Value::String(value.to_owned()));
            rest = text[length..].strip_prefix('\n').unwrap_or(&text[length..]);
            continue;
        }

        let (value, tail) = match tail.split_once('\n') {
            Some((value, tail)) => (value, tail),
            None => (tail, ""),
        };

        if value.starts_with(['[', '{', '"'])
            && let Ok(parsed) = serde_json::from_str(value)
        {
            rows.insert(name.to_owned(), parsed);
        }

        rest = tail;
    }

    rows
}

fn resolve(rows: &BTreeMap<String, Value>, value: &Value, depth: u8) -> Value {
    if depth == 0 {
        return value.clone();
    }

    match value {
        Value::String(text) => match text.strip_prefix('$') {
            Some(reference) => match rows.get(reference) {
                Some(row) => resolve(rows, row, depth - 1),
                None => value.clone(),
            },
            None => value.clone(),
        },
        Value::Array(items) => {
            Value::Array(items.iter().map(|item| resolve(rows, item, depth - 1)).collect())
        }
        Value::Object(map) => Value::Object(
            map.iter().map(|(key, value)| (key.clone(), resolve(rows, value, depth - 1))).collect(),
        ),
        Value::Bool(_) | Value::Null | Value::Number(_) => value.clone(),
    }
}

fn container(value: &Value, listing: ListingId) -> Option<Value> {
    match value {
        Value::Object(map) => {
            if let Some(car) = map.get("car")
                && number(car.get("id")) == Some(listing.number())
                && map.contains_key("carDetails")
            {
                return Some(value.clone());
            }

            map.values().find_map(|child| container(child, listing))
        }
        Value::Array(items) => items.iter().find_map(|item| container(item, listing)),
        Value::Bool(_) | Value::Null | Value::Number(_) | Value::String(_) => None,
    }
}

fn labelled(value: &Value, key: &str) -> Option<Value> {
    match value {
        Value::Object(map) => {
            if let Some(labelled) = map.get(key).and_then(Value::as_object)
                && labelled.values().all(Value::is_string)
            {
                return Some(Value::Object(labelled.clone()));
            }

            map.values().find_map(|child| labelled(child, key))
        }
        Value::Array(items) => items.iter().find_map(|item| labelled(item, key)),
        Value::Bool(_) | Value::Null | Value::Number(_) | Value::String(_) => None,
    }
}

fn number(value: Option<&Value>) -> Option<u64> {
    match value? {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.parse::<u64>().ok(),
        Value::Array(_) | Value::Bool(_) | Value::Null | Value::Object(_) => None,
    }
}
