use shopper_domain::buying::offer::Money;
use shopper_domain::buying::value::Number;
use shopper_domain::watch::WatchCadence;

// the shopper's own words in the messages it lays out, in the language of what they stand beside
#[derive(Debug, PartialEq, Eq)]
pub struct Phrases {
    pub take: &'static str,
    pub next: &'static str,
    pub ask_first: &'static str,
    pub nearest: &'static str,
    pub no_price: &'static str,
    pub such_ask: &'static str,
    pub a_year: &'static str,
    pub pros: &'static str,
    pub cons: &'static str,
    pub to_ask: &'static str,
    pub how_chosen: &'static str,
    pub seen: &'static str,
    pub unfinished: &'static str,
    pub open: &'static str,
    pub watch: &'static str,
    pub stop: &'static str,
    pub stop_watching: &'static str,
    pub starting: &'static str,
    pub stopped: &'static str,
    pub failed: &'static str,
    pub reported: &'static str,
    pub watching: &'static str,
    pub until: &'static str,
    pub reviews: &'static str,
    pub asking: &'static str,
    pub looking: &'static str,
    pub so_far: &'static str,
    pub nothing: &'static str,
    pub read: &'static str,
    pub trying_again: &'static str,
    thousands: char,
    cadences: [&'static str; 4],
}

impl Phrases {
    const ENGLISH: Phrases = Phrases {
        take: "Take it",
        next: "Next best",
        ask_first: "Ask about it first",
        nearest: "Nearest, not good enough yet",
        no_price: "no price given",
        such_ask: "Such offers ask",
        a_year: "A year with it",
        pros: "Why this one",
        cons: "What you give up",
        to_ask: "Ask before paying",
        how_chosen: "How it was chosen",
        seen: "Offers looked at",
        unfinished: "Not looked through to the end",
        open: "Open",
        watch: "🔔 Watch for a better one",
        stop: "Stop",
        stop_watching: "Stop watching",
        starting: "Getting started…",
        stopped: "stopped",
        failed: "I couldn't finish",
        reported: "done",
        watching: "watching for a better one",
        until: "until",
        reviews: "What people say of",
        asking: "asking…",
        looking: "looking…",
        so_far: "so far",
        nothing: "nothing",
        read: "read",
        trying_again: "trying again…",
        thousands: ',',
        cadences: ["every hour", "every 6 hours", "every 12 hours", "every day"],
    };

    const RUSSIAN: Phrases = Phrases {
        take: "Берите",
        next: "Следующий вариант",
        ask_first: "Сначала спросите про этот",
        nearest: "Ближе всего, но пока не то",
        no_price: "цена не указана",
        such_ask: "Обычно просят",
        a_year: "Год обойдётся в",
        pros: "Почему этот",
        cons: "Чем придётся поступиться",
        to_ask: "Спросить до оплаты",
        how_chosen: "Как выбирал",
        seen: "Просмотрено",
        unfinished: "Просмотрены не до конца",
        open: "Открыть",
        watch: "🔔 Следить, не появится ли лучше",
        stop: "Остановить",
        stop_watching: "Больше не следить",
        starting: "Начинаю…",
        stopped: "остановлено",
        failed: "не получилось закончить",
        reported: "готово",
        watching: "слежу, не появится ли лучше",
        until: "до",
        reviews: "Что говорят про",
        asking: "спрашиваю…",
        looking: "ищет…",
        so_far: "пока",
        nothing: "ничего",
        read: "прочитано",
        trying_again: "пробует ещё раз…",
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
