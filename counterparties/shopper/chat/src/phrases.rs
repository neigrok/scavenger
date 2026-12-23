use shopper_domain::buying::criteria::Concern;
use shopper_domain::buying::offer::Money;
use shopper_domain::buying::value::{Number, Value};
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
    pub of_it_lost: &'static str,
    pub would_lead: &'static str,
    pub if_answered: &'static str,
    pub only_if: &'static str,
    pub leads_while: &'static str,
    pub against: &'static str,
    pub pros: &'static str,
    pub cons: &'static str,
    pub to_ask: &'static str,
    pub why_score: &'static str,
    pub nobody_says: &'static str,
    pub source: &'static str,
    pub yes: &'static str,
    pub no: &'static str,
    pub how_chosen: &'static str,
    pub seen: &'static str,
    pub ruled_out: &'static str,
    pub good_from: &'static str,
    pub unfinished: &'static str,
    pub counted: &'static str,
    pub not_counted: &'static str,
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
    concerns: [&'static str; 6],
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
        of_it_lost: "of it lost in price",
        would_lead: "Would be the best",
        if_answered: " if its seller answers well on",
        only_if: "Take it only if its seller answers well on",
        leads_while: "Leads only by",
        against: "against",
        pros: "Why this one",
        cons: "What you give up",
        to_ask: "Ask before paying",
        why_score: "How it scores",
        nobody_says: "nobody says",
        source: "source",
        yes: "yes",
        no: "no",
        how_chosen: "How it was chosen",
        seen: "Offers looked at",
        ruled_out: "ruled out",
        good_from: "good enough from",
        unfinished: "Not looked through to the end",
        counted: "What counted",
        not_counted: "Not taken into account",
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
        concerns: [
            "safety",
            "reliability",
            "everyday use",
            "cost",
            "resale",
            "its past",
        ],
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
        of_it_lost: "из них потеря в цене",
        would_lead: "Станет лучшим",
        if_answered: ", если продавец хорошо ответит про",
        only_if: "Берите, только если продавец хорошо ответит про",
        leads_while: "Впереди только благодаря одному",
        against: "против",
        pros: "Почему этот",
        cons: "Чем придётся поступиться",
        to_ask: "Спросить до оплаты",
        why_score: "Из чего оценка",
        nobody_says: "не указано",
        source: "источник",
        yes: "да",
        no: "нет",
        how_chosen: "Как выбирал",
        seen: "Просмотрено",
        ruled_out: "отсеяно",
        good_from: "годится от",
        unfinished: "Просмотрены не до конца",
        counted: "Что учитывалось",
        not_counted: "Не учтено",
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
        concerns: [
            "безопасность",
            "надёжность",
            "удобство",
            "расходы",
            "перепродажа",
            "история",
        ],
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

    pub fn concern(&self, concern: Concern) -> &'static str {
        let [harm, failure, fit, cost, parting, past] = self.concerns;

        match concern {
            Concern::Harm => harm,
            Concern::Failure => failure,
            Concern::Fit => fit,
            Concern::Cost => cost,
            Concern::Parting => parting,
            Concern::Past => past,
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

    // 27,000 and 2015: only what is too large to be a year is set in groups
    pub fn number(&self, number: Number) -> String {
        const GROUPED_FROM: f64 = 10_000.0;

        if number.value().abs() < GROUPED_FROM {
            return number.to_string();
        }

        self.grouped(number)
    }

    pub fn money(&self, money: &Money) -> String {
        format!(
            "{} {}",
            self.grouped(money.amount()),
            money.currency().as_str()
        )
    }

    pub fn value(&self, value: &Value) -> String {
        match value {
            Value::Flag(true) => self.yes.to_owned(),
            Value::Flag(false) => self.no.to_owned(),
            Value::Number(number) => self.number(*number),
            Value::Text(text) => match text.to_lowercase().as_str() {
                "yes" => self.yes.to_owned(),
                "no" => self.no.to_owned(),
                _ => text.clone(),
            },
        }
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
