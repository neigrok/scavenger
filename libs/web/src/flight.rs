use std::collections::BTreeMap;

use serde_json::Value;

// the data a Next.js page streams beside its markup: rows, each named by a hex id, that refer to one another
pub struct Rows {
    rows: BTreeMap<String, Value>,
}

impl Rows {
    pub fn new(html: &str) -> Self {
        let stream = pushed(html).concat();

        Self {
            rows: rows(&stream),
        }
    }

    // the rows that are objects with all of these keys, each with what it refers to in place
    pub fn objects(&self, keys: &[&str]) -> Vec<Value> {
        self.rows
            .values()
            .filter(|row| keys.iter().all(|key| row.get(key).is_some()))
            .map(|row| resolve(&self.rows, row, 64))
            .collect()
    }

    pub fn resolved(&self) -> impl Iterator<Item = Value> + '_ {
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
