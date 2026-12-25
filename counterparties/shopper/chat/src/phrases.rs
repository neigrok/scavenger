use shopper_domain::buying::offer::Money;
use shopper_domain::buying::value::Number;
use shopper_domain::watch::WatchCadence;

// the shopper's own words in the messages no agent writes, in the language of what they stand beside
#[derive(Debug, PartialEq, Eq)]
pub struct Phrases {
    pub starting: &'static str,
    pub stopped: &'static str,
    pub failed: &'static str,
    pub reported: &'static str,
    pub watching: &'static str,
    pub until: &'static str,
    thousands: char,
    cadences: [&'static str; 4],
}

impl Phrases {
    const ENGLISH: Phrases = Phrases {
        starting: "Getting started…",
        stopped: "I stopped looking.",
        failed: "I couldn't finish this one.",
        reported: "Done.",
        watching: "I'm watching for a better one",
        until: "until",
        thousands: ',',
        cadences: ["every hour", "every 6 hours", "every 12 hours", "every day"],
    };

    const RUSSIAN: Phrases = Phrases {
        starting: "Начинаю…",
        stopped: "Больше не ищу.",
        failed: "Не получилось закончить.",
        reported: "Готово.",
        watching: "Слежу, не появится ли лучше",
        until: "до",
        thousands: '\u{a0}',
        cadences: [
            "каждый час",
            "каждые 6 часов",
            "каждые 12 часов",
            "каждый день",
        ],
    };

    pub fn beside(text: &str) -> &'static Phrases {
        let is_cyrillic = |letter: char| ('\u{400}'..='\u{4ff}').contains(&letter);

        match text.chars().any(is_cyrillic) {
            true => &Self::RUSSIAN,
            false => &Self::ENGLISH,
        }
    }

    pub fn cadence(&self, cadence: WatchCadence) -> &'static str {
        let [hourly, every_6_hours, every_12_hours, daily] = self.cadences;

        match cadence {
            WatchCadence::Hourly => hourly,
            WatchCadence::Every6Hours => every_6_hours,
            WatchCadence::Every12Hours => every_12_hours,
            WatchCadence::Daily => daily,
        }
    }

    pub fn money(&self, money: &Money) -> String {
        format!(
            "{} {}",
            self.grouped(money.amount()),
            money.currency().as_str()
        )
    }

    fn grouped(&self, number: Number) -> String {
        let whole = number.value().round() as i64;
        let digits = whole.unsigned_abs().to_string();
        let mut grouped = String::new();
        for (index, digit) in digits.chars().enumerate() {
            if index > 0 && (digits.len() - index).is_multiple_of(3) {
                grouped.push(self.thousands);
            }
            grouped.push(digit);
        }

        match whole < 0 {
            true => format!("-{grouped}"),
            false => grouped,
        }
    }
}
