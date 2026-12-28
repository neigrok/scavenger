use order_content::offer::OfferValue;
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

pub fn age(at: OffsetDateTime, now: OffsetDateTime) -> String {
    let minutes = (now - at).whole_minutes();

    match minutes {
        ..1 => "just now".to_owned(),
        1..120 => format!("{minutes} min ago"),
        120..2880 => format!("{} h ago", minutes / 60),
        2880.. => format!("{} days ago", minutes / 1440),
    }
}

pub fn written_time(at: OffsetDateTime) -> Value {
    match at.format(&Rfc3339) {
        Ok(text) => Value::from(text),
        Err(_) => Value::Null,
    }
}

// a stranger's words on one line, with nothing in them a terminal would act on
pub fn one_line(words: &str) -> String {
    let plain = |letter: char| if letter.is_control() { ' ' } else { letter };

    words.chars().map(plain).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

// a stranger's words whole, each line marked, so none of them can pass for a line of scout's own
pub fn quoted(words: &str) -> Vec<String> {
    let plain = |letter: &char| !letter.is_control();

    words
        .lines()
        .map(|line| format!("  | {}", line.chars().filter(plain).collect::<String>()))
        .collect()
}

pub fn grouped(digits: &str) -> String {
    let (whole, rest) = digits.split_at(digits.find('.').unwrap_or(digits.len()));
    if !whole.chars().all(|letter| letter.is_ascii_digit()) {
        return digits.to_owned();
    }

    let mut grouped = String::new();
    for (at, digit) in whole.chars().enumerate() {
        if at > 0 && (whole.len() - at) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }

    grouped + rest
}

pub fn listed_value(value: &OfferValue) -> String {
    match value {
        OfferValue::Flag(true) => "yes".to_owned(),
        OfferValue::Flag(false) => "no".to_owned(),
        OfferValue::Number(number) => number.to_string(),
        OfferValue::Text(text) => one_line(text),
    }
}

pub fn listed_json(value: Option<&OfferValue>) -> Value {
    json!(value)
}
