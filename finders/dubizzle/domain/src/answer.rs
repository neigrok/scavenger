use std::collections::BTreeSet;

use finder_domain::answer::Answer;
use time::OffsetDateTime;

use crate::listing::Aed;
use crate::query::{HOT_FOR, Query};
use crate::reading::OrderReading;

pub const REASON_BYTES: usize = 2000;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the budget amount `{0}` isn't a number")]
pub struct BudgetError(String);

// the most the seeker pays, as the order states it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Budget {
    dirhams: Aed,
    currency: String,
}

impl Budget {
    // Dubizzle prices in whole dirhams, so the fils of a decimal amount are dropped
    pub fn parse(amount: &str, currency: &str) -> Result<Self, BudgetError> {
        let whole = match amount.split_once('.') {
            Some((whole, fraction)) if fraction.chars().all(|digit| digit.is_ascii_digit()) => {
                whole
            }
            Some(_) => return Err(BudgetError(amount.to_owned())),
            None => amount,
        };

        let Ok(dirhams) = whole.parse::<u64>() else {
            return Err(BudgetError(amount.to_owned()));
        };

        Ok(Self {
            dirhams: Aed::new(dirhams),
            currency: currency.to_ascii_uppercase(),
        })
    }
}

impl OrderReading {
    // the reading is a proposal: it is a yes only once every search has words to type, and the budget is in
    // the dirhams Dubizzle prices in
    pub fn answer(self, budget: Option<Budget>, published_at: OffsetDateTime) -> Answer<Query> {
        let (searches, caveats) = match self {
            OrderReading::Unservable { reason } => return Answer::No { reason },
            OrderReading::Search { searches, caveats } => (searches, caveats),
        };

        if searches.is_empty() {
            return Answer::No {
                reason: "The order was read as a search with nothing to look for.".to_owned(),
            };
        }

        if let Some(wordless) = searches.iter().find(|search| search.words().is_empty()) {
            return Answer::No {
                reason: format!(
                    "The order was read as a search in {} with no words to type, so it would find \
                     everything there.",
                    wordless.section().name()
                ),
            };
        }

        let cap = match budget {
            None => None,
            Some(budget) if budget.currency == "AED" => Some(budget.dirhams),
            Some(budget) => {
                return Answer::No {
                    reason: format!(
                        "Dubizzle prices in AED, and the order's budget is in {}.",
                        budget.currency
                    ),
                };
            }
        };

        // the order's budget is the seeker's own number for a thing to buy: it stands over one read from its
        // text. It names no time, so a rent keeps the one read for its section's period
        let searches = searches
            .into_iter()
            .map(|search| match (cap, search.section().rent_period()) {
                (Some(cap), None) => search.with_max_price(cap),
                (Some(_), Some(_)) | (None, _) => search,
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();

        let described = searches.iter().map(|search| search.describe()).collect::<Vec<_>>();
        let mut reason = format!(
            "Watching Dubizzle for {}, for two days.",
            described.join("; or ")
        );

        if !caveats.is_empty() {
            let close = match caveats.len() {
                1 => "that's",
                _ => "those are",
            };

            reason.push_str(&format!(
                " A listing may not say {}: {close} yours to judge.",
                caveats.join(" or ")
            ));
        }

        let mut cut = reason.len().min(REASON_BYTES);

        while !reason.is_char_boundary(cut) {
            cut -= 1;
        }

        reason.truncate(cut);

        Answer::Yes {
            query: Query::new(searches, published_at + HOT_FOR),
            reason,
        }
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;
    use crate::search::{Emirate, Search, Section};

    fn corollas() -> OrderReading {
        OrderReading::Search {
            searches: vec![
                Search::new(
                    Section::Motors,
                    "toyota corolla",
                    Some(Aed::new(60000)),
                    Some(Emirate::Dubai),
                ),
                Search::new(
                    Section::Motors,
                    "toyota  COROLLA",
                    Some(Aed::new(60000)),
                    Some(Emirate::Dubai),
                ),
            ],
            caveats: vec!["the service history".to_owned()],
        }
    }

    #[test]
    fn an_order_is_watched_for_two_days_within_its_budget() {
        let budget = Budget::parse("40000.00", "aed").unwrap();

        let answer = corollas().answer(Some(budget), datetime!(2026-12-13 10:00 UTC));

        assert_eq!(
            answer,
            Answer::Yes {
                query: Query::new(
                    vec![Search::new(
                        Section::Motors,
                        "toyota corolla",
                        Some(Aed::new(40000)),
                        Some(Emirate::Dubai)
                    )],
                    datetime!(2026-12-15 10:00 UTC)
                ),
                reason: "Watching Dubizzle for \"toyota corolla\" in Motors, up to 40,000 AED, in \
                         Dubai, for two days. A listing may not say the service history: that's \
                         yours to judge."
                    .to_owned(),
            }
        );
    }

    #[test]
    fn a_budget_caps_what_is_bought_and_leaves_a_rent_its_own_period() {
        let budget = Budget::parse("45000", "AED").unwrap();
        let bought_or_rented = OrderReading::Search {
            searches: vec![
                Search::new(Section::Motors, "toyota corolla", None, None),
                Search::new(
                    Section::RentalCars,
                    "toyota corolla",
                    Some(Aed::new(3000)),
                    None,
                ),
                Search::new(
                    Section::PropertyForRent,
                    "studio",
                    Some(Aed::new(60000)),
                    Some(Emirate::Dubai),
                ),
            ],
            caveats: Vec::new(),
        };

        let answer = bought_or_rented.answer(Some(budget), datetime!(2026-12-13 10:00 UTC));

        assert_eq!(
            answer.reason(),
            "Watching Dubizzle for \"toyota corolla\" in Motors, up to 45,000 AED, anywhere in the \
             UAE; or \"toyota corolla\" in Rental Cars, up to 3,000 AED a month, anywhere in the UAE; \
             or \"studio\" in Property for Rent, up to 60,000 AED a year, in Dubai, for two days."
        );
    }

    #[test]
    fn a_budget_outside_aed_is_a_no_that_names_its_currency() {
        let budget = Budget::parse("10000", "USD").unwrap();

        let answer = corollas().answer(Some(budget), datetime!(2026-12-13 10:00 UTC));

        assert_eq!(
            answer.reason(),
            "Dubizzle prices in AED, and the order's budget is in USD."
        );
    }

    #[test]
    fn a_search_with_no_words_is_a_no() {
        let reading = OrderReading::Search {
            searches: vec![Search::new(Section::Classifieds, "  ", None, None)],
            caveats: Vec::new(),
        };

        let answer = reading.answer(None, datetime!(2026-12-13 10:00 UTC));

        assert_eq!(
            answer.reason(),
            "The order was read as a search in Classifieds with no words to type, so it would \
             find everything there."
        );
    }

    #[test]
    fn an_unreadable_budget_is_an_error_that_quotes_it() {
        let error = Budget::parse("forty thousand", "AED").unwrap_err();

        assert_eq!(
            error.to_string(),
            "the budget amount `forty thousand` isn't a number"
        );
    }
}
