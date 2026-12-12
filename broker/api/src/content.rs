use std::collections::BTreeMap;
use std::str::FromStr;

use broker_domain::order::Content;
use serde_json::value::RawValue;
use serde_json::{Number, Value};

use crate::api_error::{ApiError, ErrorCode};

pub fn read_content(field: &str, raw: &RawValue) -> Result<Content, ApiError> {
    let value: Value = serde_json::from_str(raw.get()).map_err(|error| {
        ApiError::new(
            ErrorCode::Invalid,
            format!("{field} can't be read, counting from its first character: {error}"),
        )
    })?;

    if !value.is_object() {
        return Err(ApiError::new(
            ErrorCode::Invalid,
            format!("{field} must be a JSON object"),
        ));
    }

    let canonical = canonical_value(value).to_string();

    Ok(Content::new(raw.get().to_string(), canonical))
}

pub fn content_out(content: &Content) -> Box<RawValue> {
    match RawValue::from_string(content.text().to_string()) {
        Ok(raw) => raw,
        Err(error) => unreachable!("content is read as JSON before it is kept: {error}"),
    }
}

fn canonical_value(value: Value) -> Value {
    match value {
        Value::Number(number) => Value::Number(canonical_number(&number)),
        Value::Array(items) => Value::Array(items.into_iter().map(canonical_value).collect()),
        Value::Object(fields) => {
            let sorted: BTreeMap<String, Value> =
                fields.into_iter().map(|(key, value)| (key, canonical_value(value))).collect();
            Value::Object(sorted.into_iter().collect())
        }
        Value::Null | Value::Bool(_) | Value::String(_) => value,
    }
}

fn canonical_number(number: &Number) -> Number {
    let text = number.to_string();
    let (sign, unsigned) = match text.strip_prefix('-') {
        Some(unsigned) => ("-", unsigned),
        None => ("", text.as_str()),
    };
    let (mantissa, exponent) = unsigned.split_once(['e', 'E']).unwrap_or((unsigned, "0"));
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));

    let digits = format!("{whole}{fraction}");
    let significant = digits.trim_start_matches('0').trim_end_matches('0');
    if significant.is_empty() {
        return Number::from(0u8);
    }

    let trailing_zeros = digits.len() - digits.trim_end_matches('0').len();
    let scaled = exponent
        .parse::<i128>()
        .ok()
        .and_then(|exponent| exponent.checked_sub(fraction.len() as i128))
        .and_then(|exponent| exponent.checked_add(trailing_zeros as i128));
    let Some(scaled) = scaled else {
        return number.clone();
    };

    let canonical = match scaled {
        0 => format!("{sign}{significant}"),
        _ => format!("{sign}{significant}e{scaled}"),
    };

    Number::from_str(&canonical).unwrap_or_else(|_| number.clone())
}

#[cfg(test)]
mod tests {
    use serde_json::value::RawValue;

    use super::read_content;

    #[test]
    fn content_compares_by_value_and_returns_as_sent() {
        let sent = [
            r#"{"price": 150, "want": "Camry", "id": 98765432109876543210}"#,
            r#"{ "id": 98765432109876543210, "want": "Camry", "price": 1.50e2 }"#,
            r#"{"price": 150, "want": "Camry", "id": 98765432109876543211}"#,
            r#"{"price": -0.0, "want": "Camry"}"#,
            r#"{"price": 0, "want": "Camry"}"#,
        ]
        .map(|text| {
            read_content("content", &RawValue::from_string(text.to_string()).unwrap()).unwrap()
        });

        let canonicals = sent.each_ref().map(|content| content.canonical());
        assert_eq!(
            canonicals,
            [
                r#"{"id":9876543210987654321e+1,"price":15e+1,"want":"Camry"}"#,
                r#"{"id":9876543210987654321e+1,"price":15e+1,"want":"Camry"}"#,
                r#"{"id":98765432109876543211,"price":15e+1,"want":"Camry"}"#,
                r#"{"price":0,"want":"Camry"}"#,
                r#"{"price":0,"want":"Camry"}"#,
            ]
        );
        assert_eq!(
            sent[1].text(),
            r#"{ "id": 98765432109876543210, "want": "Camry", "price": 1.50e2 }"#
        );
    }
}
