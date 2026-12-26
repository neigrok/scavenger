use std::fmt;

use counterparty_domain::answer::Answer;

use crate::ad::Aed;
use crate::catalogue::{Catalogue, Coverage};
use crate::market::Market;
use crate::query::{Alternative, Bounds, CarQuery};
use crate::reading::Reading;

pub const REASON_BYTES: usize = 2000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Currency(String);

impl Currency {
    pub fn new(code: &str) -> Result<Self, BudgetError> {
        let letters = code.len() == 3 && code.chars().all(|c| c.is_ascii_alphabetic());

        if !letters {
            return Err(BudgetError::Currency(code.to_owned()));
        }

        Ok(Self(code.to_ascii_uppercase()))
    }

    pub fn aed() -> Self {
        Self("AED".to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Currency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Budget {
    amount: Aed,
    currency: Currency,
}

impl Budget {
    pub fn new(amount: Aed, currency: Currency) -> Self {
        Self { amount, currency }
    }

    // CarSwitch prices in whole dirhams, so the fils of a decimal amount are dropped
    pub fn parse(amount: &str, currency: &str) -> Result<Self, BudgetError> {
        let dirhams = match amount.split_once('.') {
            Some((dirhams, fils)) if fils.chars().all(|digit| digit.is_ascii_digit()) => dirhams,
            Some(_) => return Err(BudgetError::Amount(amount.to_owned())),
            None => amount,
        };

        let Ok(dirhams) = dirhams.parse::<i64>() else {
            return Err(BudgetError::Amount(amount.to_owned()));
        };

        let currency = Currency::new(currency)?;

        Ok(Self::new(Aed::new(dirhams), currency))
    }

    pub fn amount(&self) -> Aed {
        self.amount
    }

    pub fn currency(&self) -> &Currency {
        &self.currency
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BudgetError {
    #[error("the budget amount `{0}` isn't a number")]
    Amount(String),
    #[error("the budget currency `{0}` isn't an ISO 4217 code")]
    Currency(String),
}

impl Reading {
    // the reading is a proposal: it is a yes only once every alternative is in the catalogue, within the
    // budget, and narrows the search to something
    pub fn answer(self, budget: Option<Budget>, catalogue: &Catalogue) -> Answer<CarQuery> {
        match Accepted::new(self, budget, catalogue) {
            Ok(accepted) => Answer::Yes {
                reason: accepted.reason(catalogue),
                query: accepted.query,
            },
            Err(refused) => Answer::No { reason: refused.0 },
        }
    }
}

struct Accepted {
    query: CarQuery,
    caveats: Vec<String>,
}

impl Accepted {
    fn new(
        reading: Reading,
        budget: Option<Budget>,
        catalogue: &Catalogue,
    ) -> Result<Self, Refused> {
        let (alternatives, caveats) = match reading {
            Reading::Unservable { reason } => return Err(Refused(reason)),
            Reading::Search {
                alternatives,
                caveats,
            } => (alternatives, caveats),
        };

        if alternatives.is_empty() {
            return Err(Refused(
                "the order was read as a search with no alternative to look for".to_owned(),
            ));
        }

        let market = catalogue.market();

        every_slug_listed(&alternatives, catalogue)?;

        let alternatives = within_budget(market, alternatives, budget)?;

        bounds_ordered(&alternatives)?;
        every_alternative_narrows(&alternatives)?;

        Ok(Self {
            query: CarQuery::new(alternatives),
            caveats,
        })
    }

    fn reason(&self, catalogue: &Catalogue) -> String {
        let mut reason = format!(
            "Watching {} for {}.",
            catalogue.market().name(),
            self.query.describe(catalogue)
        );

        if let Some(sentence) = caveats_sentence(catalogue.market(), &self.caveats) {
            reason.push(' ');
            reason.push_str(&sentence);
        }

        fit(reason)
    }
}

struct Refused(String);

fn every_slug_listed(alternatives: &[Alternative], catalogue: &Catalogue) -> Result<(), Refused> {
    let market = catalogue.market().name();

    for alternative in alternatives {
        for city in alternative.cities() {
            if catalogue.lists_city(city) {
                continue;
            }

            return Err(Refused(format!(
                "the order was read for `{city}`, which {market} doesn't list as a city"
            )));
        }

        for body in alternative.bodies() {
            if catalogue.lists_body(body) {
                continue;
            }

            return Err(Refused(format!(
                "the order was read as `{body}`, which {market} doesn't list as a body"
            )));
        }
    }

    match catalogue.coverage() {
        Coverage::Everything => every_model_listed(alternatives, catalogue),
        Coverage::InStock => Ok(()),
    }
}

fn every_model_listed(alternatives: &[Alternative], catalogue: &Catalogue) -> Result<(), Refused> {
    let market = catalogue.market().name();

    for alternative in alternatives {
        for choice in alternative.models() {
            let Some(model) = choice.model() else {
                if catalogue.lists_make(choice.make()) {
                    continue;
                }

                return Err(Refused(format!(
                    "the order was read as `{}`, which {market} doesn't list as a make",
                    choice.make()
                )));
            };

            if catalogue.lists_model(choice.make(), model) {
                continue;
            }

            return Err(Refused(format!(
                "the order was read as `{}/{model}`, which {market} doesn't list",
                choice.make()
            )));
        }
    }

    Ok(())
}

fn within_budget(
    market: Market,
    alternatives: Vec<Alternative>,
    budget: Option<Budget>,
) -> Result<Vec<Alternative>, Refused> {
    let Some(budget) = budget else {
        return Ok(alternatives);
    };

    if budget.currency() != &Currency::aed() {
        return Err(Refused(format!(
            "the budget is in {}; {} prices are in AED",
            budget.currency(),
            market.name()
        )));
    }

    let capped =
        alternatives.into_iter().map(|alternative| alternative.capped(budget.amount())).collect();

    Ok(capped)
}

fn bounds_ordered(alternatives: &[Alternative]) -> Result<(), Refused> {
    for (index, alternative) in alternatives.iter().enumerate() {
        let at = ordinal(index + 1);

        ordered(alternative.year(), &at, "a year")?;
        ordered(alternative.km(), &at, "a mileage")?;
        ordered(alternative.price(), &at, "a price")?;
    }

    Ok(())
}

fn ordered<T: PartialOrd + fmt::Display>(
    bounds: &Bounds<T>,
    at: &str,
    what: &str,
) -> Result<(), Refused> {
    let (Some(min), Some(max)) = (bounds.min(), bounds.max()) else {
        return Ok(());
    };

    if min <= max {
        return Ok(());
    }

    Err(Refused(format!(
        "the {at} alternative asks for {what} from {min} to {max}, which matches no car"
    )))
}

fn every_alternative_narrows(alternatives: &[Alternative]) -> Result<(), Refused> {
    for (index, alternative) in alternatives.iter().enumerate() {
        if alternative.narrows() {
            continue;
        }

        let at = ordinal(index + 1);

        return Err(Refused(format!(
            "the {at} alternative gives nothing to search by, so it would match every car"
        )));
    }

    Ok(())
}

fn caveats_sentence(market: Market, caveats: &[String]) -> Option<String> {
    if caveats.is_empty() {
        return None;
    }

    let listed = joined_or(caveats);
    let close = if caveats.len() == 1 {
        "that's"
    } else {
        "those are"
    };

    Some(format!(
        "{} doesn't show {listed}: {close} yours to judge.",
        market.name()
    ))
}

fn joined_or(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [only] => only.clone(),
        [first, second] => format!("{first} or {second}"),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

fn ordinal(at: usize) -> String {
    let word = match at {
        1 => "first",
        2 => "second",
        3 => "third",
        4 => "fourth",
        5 => "fifth",
        6 => "sixth",
        7 => "seventh",
        8 => "eighth",
        9 => "ninth",
        10 => "tenth",
        other => return format!("{other}th"),
    };

    word.to_owned()
}

fn fit(reason: String) -> String {
    if reason.len() <= REASON_BYTES {
        return reason;
    }

    let mut cut = REASON_BYTES;

    while !reason.is_char_boundary(cut) {
        cut -= 1;
    }

    reason[..cut].to_owned()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::ad::{Kilometres, Year};
    use crate::catalogue::{BodySlug, CitySlug, Make, MakeSlug, ModelSlug};
    use crate::query::{Bounds, ModelChoice};

    fn catalogue() -> Catalogue {
        let cities = BTreeMap::from([
            (CitySlug::new("dubai").unwrap(), "Dubai".to_owned()),
            (CitySlug::new("abudhabi").unwrap(), "Abu Dhabi".to_owned()),
        ]);

        let toyota = Make::new(
            "Toyota".to_owned(),
            BTreeMap::from([(ModelSlug::new("camry").unwrap(), "Camry".to_owned())]),
        );
        let chevrolet = Make::new(
            "Chevrolet".to_owned(),
            BTreeMap::from([(ModelSlug::new("tahoe").unwrap(), "Tahoe".to_owned())]),
        );
        let makes = BTreeMap::from([
            (MakeSlug::new("toyota").unwrap(), toyota),
            (MakeSlug::new("chevrolet").unwrap(), chevrolet),
        ]);

        let bodies = BTreeMap::from([(BodySlug::new("suv").unwrap(), "SUV".to_owned())]);

        Catalogue::new(
            Market::new("CarSwitch", "carswitch.com", "condition"),
            cities,
            makes,
            bodies,
        )
    }

    fn camry() -> Alternative {
        Alternative::new(
            vec![CitySlug::new("dubai").unwrap()],
            vec![ModelChoice::new(
                MakeSlug::new("toyota").unwrap(),
                Some(ModelSlug::new("camry").unwrap()),
            )],
            Vec::new(),
            Bounds::new(Some(Year::new(2020)), Some(Year::new(2020))),
            Bounds::new(None, None),
            Bounds::new(None, Some(Aed::new(55000))),
            None,
        )
    }

    fn tahoe() -> Alternative {
        Alternative::new(
            Vec::new(),
            vec![ModelChoice::new(
                MakeSlug::new("chevrolet").unwrap(),
                Some(ModelSlug::new("tahoe").unwrap()),
            )],
            Vec::new(),
            Bounds::new(Some(Year::new(2018)), None),
            Bounds::new(None, None),
            Bounds::new(None, Some(Aed::new(90000))),
            None,
        )
    }

    fn order_with_ceramic_coating() -> Reading {
        Reading::search(vec![camry(), tahoe()], vec!["ceramic coating".to_owned()])
    }

    fn refusal(reading: Reading) -> String {
        let answer = reading.answer(None, &catalogue());

        match answer {
            Answer::No { reason } => reason,
            Answer::Yes { reason, .. } => panic!("expected a no, got: {reason}"),
        }
    }

    #[test]
    fn a_two_part_order_reads_as_the_owner_would_say_it() {
        let answer = order_with_ceramic_coating().answer(None, &catalogue());

        assert_eq!(
            answer.reason(),
            "Watching CarSwitch for a Toyota Camry, 2020, up to 55,000 AED, in Dubai; or a \
             Chevrolet Tahoe, 2018 or newer, up to 90,000 AED, anywhere in the UAE. CarSwitch \
             doesn't show ceramic coating: that's yours to judge."
        );
        assert_eq!(answer.query().unwrap().alternatives().len(), 2);
    }

    #[test]
    fn an_unservable_order_is_a_no_in_its_own_words() {
        let answer =
            Reading::unservable("the order wants a rental".to_owned()).answer(None, &catalogue());

        assert_eq!(answer.reason(), "the order wants a rental");
        assert!(answer.query().is_none());
    }

    #[test]
    fn a_model_carswitch_does_not_list_is_a_no_that_names_it() {
        let supra = Alternative::new(
            Vec::new(),
            vec![ModelChoice::new(
                MakeSlug::new("toyota").unwrap(),
                Some(ModelSlug::new("supra").unwrap()),
            )],
            Vec::new(),
            Bounds::new(None, None),
            Bounds::new(None, None),
            Bounds::new(None, Some(Aed::new(55000))),
            None,
        );

        assert_eq!(
            refusal(Reading::search(vec![supra], Vec::new())),
            "the order was read as `toyota/supra`, which CarSwitch doesn't list"
        );
    }

    #[test]
    fn a_budget_is_read_in_whole_dirhams() {
        let budget = Budget::parse("55000.50", "aed").unwrap();

        assert_eq!(budget, Budget::new(Aed::new(55000), Currency::aed()));
    }

    #[test]
    fn an_unreadable_budget_amount_is_an_error_that_quotes_it() {
        let error = Budget::parse("55,000", "AED").unwrap_err();

        assert_eq!(
            error.to_string(),
            "the budget amount `55,000` isn't a number"
        );
    }

    #[test]
    fn a_budget_outside_aed_is_a_no_that_names_the_currency() {
        let budget = Budget::parse("15000.00", "usd").unwrap();
        let answer = order_with_ceramic_coating().answer(Some(budget), &catalogue());

        assert_eq!(
            answer.reason(),
            "the budget is in USD; CarSwitch prices are in AED"
        );
    }

    #[test]
    fn a_budget_in_aed_caps_every_alternative() {
        let budget = Budget::new(Aed::new(55000), Currency::aed());
        let answer = order_with_ceramic_coating().answer(Some(budget), &catalogue());

        let Some(query) = answer.query() else {
            panic!("expected a yes, got: {}", answer.reason());
        };

        let caps = query
            .alternatives()
            .iter()
            .map(|alternative| *alternative.price().max().unwrap())
            .collect::<Vec<_>>();

        assert_eq!(caps, [Aed::new(55000), Aed::new(55000)]);
    }

    #[test]
    fn a_reversed_year_is_a_no_that_quotes_both_ends() {
        let reversed = Alternative::new(
            Vec::new(),
            vec![ModelChoice::new(MakeSlug::new("toyota").unwrap(), None)],
            Vec::new(),
            Bounds::new(Some(Year::new(2022)), Some(Year::new(2020))),
            Bounds::new(None, None),
            Bounds::new(None, None),
            None,
        );

        let reading = Reading::search(vec![camry(), reversed], Vec::new());

        assert_eq!(
            refusal(reading),
            "the second alternative asks for a year from 2022 to 2020, which matches no car"
        );
    }

    #[test]
    fn an_alternative_with_nothing_to_search_by_is_a_no() {
        let wide = Alternative::new(
            vec![CitySlug::new("dubai").unwrap()],
            Vec::new(),
            Vec::new(),
            Bounds::new(None, None),
            Bounds::new(None, None),
            Bounds::new(None, None),
            None,
        );

        let reading = Reading::search(vec![camry(), wide], Vec::new());

        assert_eq!(
            refusal(reading),
            "the second alternative gives nothing to search by, so it would match every car"
        );
    }

    #[test]
    fn a_mileage_bound_is_written_with_its_unit() {
        let reversed = Alternative::new(
            Vec::new(),
            vec![ModelChoice::new(MakeSlug::new("toyota").unwrap(), None)],
            Vec::new(),
            Bounds::new(None, None),
            Bounds::new(Some(Kilometres::new(90000)), Some(Kilometres::new(20000))),
            Bounds::new(None, None),
            None,
        );

        assert_eq!(
            refusal(Reading::search(vec![reversed], Vec::new())),
            "the first alternative asks for a mileage from 90,000 km to 20,000 km, which matches \
             no car"
        );
    }

    #[test]
    fn a_yes_stays_within_the_brokers_limit() {
        let caveats = (0..200).map(|n| format!("feature {n}")).collect();

        let answer = Reading::search(vec![camry()], caveats).answer(None, &catalogue());

        assert!(answer.reason().len() <= REASON_BYTES);
        assert!(answer.reason().is_char_boundary(answer.reason().len()));
    }

    #[test]
    fn a_model_out_of_stock_today_is_watched_for_where_the_catalogue_is_the_stock() {
        let market = Market::new("Stock Cars", "stock.example", "condition");
        let in_stock = Catalogue::from_stock(market, &[]);

        let answer = Reading::search(vec![tahoe()], Vec::new()).answer(None, &in_stock);

        let Answer::Yes { reason, .. } = answer else {
            panic!("a model that isn't in stock may come tomorrow");
        };
        assert_eq!(
            reason,
            "Watching Stock Cars for a Chevrolet Tahoe, 2018 or newer, up to 90,000 AED, \
             anywhere in the UAE."
        );
    }
}
