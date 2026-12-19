use maud::{Markup, html};
use time::OffsetDateTime;
use time::macros::format_description;
use uuid::Uuid;

use crate::forms::answer_kind::AnswerKind;

// a new form drawn again from each kind's content, so what is wanted is said in it: what was typed is left behind
pub fn start_from(links: &[(AnswerKind, String)]) -> Markup {
    html! {
        p.start-from {
            "Start from"
            @for (kind, link) in links {
                a href=(link) { (kind.label()) }
            }
        }
    }
}

pub fn readable_time(at: OffsetDateTime) -> String {
    let format = format_description!("[year]-[month]-[day] [hour]:[minute]:[second] UTC");

    match at.to_offset(time::UtcOffset::UTC).format(&format) {
        Ok(readable) => readable,
        Err(error) => unreachable!("a UTC time has every part the format names: {error}"),
    }
}

pub fn state_badge(name: &str) -> Markup {
    html! { span.state.(name) { (name) } }
}

pub fn readable_size(bytes: u64) -> String {
    let units = ["KiB", "MiB", "GiB", "TiB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }

    let mut size = bytes as f64 / 1024.0;
    let mut unit = 0;
    while size >= 1024.0 && unit + 1 < units.len() {
        size /= 1024.0;
        unit += 1;
    }

    format!("{size:.1} {}", units[unit])
}

pub fn short_id(id: Uuid) -> String {
    id.simple().to_string().chars().take(8).collect()
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    #[test]
    fn times_read_in_utc_and_sizes_in_binary_units() {
        let times = [
            readable_time(datetime!(2026-01-01 10:00:05.123 UTC)),
            readable_time(datetime!(2026-01-01 14:00:05 +04:00)),
        ];
        let sizes = [
            0,
            1023,
            1024,
            1536,
            5 * 1024 * 1024,
            1024 * 1024 * 1024,
            3 << 50,
        ]
        .map(readable_size);

        assert_eq!(
            times,
            ["2026-01-01 10:00:05 UTC", "2026-01-01 10:00:05 UTC"]
        );
        assert_eq!(
            sizes,
            [
                "0 B",
                "1023 B",
                "1.0 KiB",
                "1.5 KiB",
                "5.0 MiB",
                "1.0 GiB",
                "3072.0 TiB"
            ]
        );
    }
}
