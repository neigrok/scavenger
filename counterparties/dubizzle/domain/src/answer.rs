use std::collections::BTreeSet;

use counterparty_domain::answer::Answer;
use time::OffsetDateTime;

use crate::listing::Aed;
use crate::query::{HOT_FOR, MOST_READ, Query};
use crate::reading::OrderReading;
use crate::search::Search;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the budget amount `{0}` isn't a number")]
pub struct BudgetError(String);

// the most the owner pays, as the order states it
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
    // the reading is a proposal: it is a yes only once every search looks for something, and the budget is in
    // the dirhams Dubizzle prices in
    pub fn answer(self, budget: Option<Budget>, published_at: OffsetDateTime) -> Answer<Query> {
        let (searches, caveats) = match self.searches() {
            Ok(proposed) => proposed,
            Err(reason) => return Answer::No { reason },
        };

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

        // the order's budget is the owner's own number for a thing to buy: it stands over one read from its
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
            "Watching Dubizzle for {}, for two days. Each search is read to its newest {MOST_READ} listings.",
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

        Answer::Yes {
            query: Query::Listings {
                searches,
                hot_until: published_at + HOT_FOR,
            },
            reason,
        }
    }

    // a market order asks what all such things are offered for, so its searches have no price, and what they can't
    // check is said with the market
    pub fn market(self) -> Answer<Query> {
        let (searches, not_checked) = match self.searches() {
            Ok(proposed) => proposed,
            Err(reason) => return Answer::No { reason },
        };

        let searches = searches
            .into_iter()
            .map(Search::without_max_price)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();

        let described = searches.iter().map(|search| search.describe()).collect::<Vec<_>>();
        let mut reason = format!("Telling the market of {}.", described.join("; or "));

        if !not_checked.is_empty() {
            reason.push_str(&format!(" Not checked: {}.", not_checked.join("; ")));
        }

        Answer::Yes {
            query: Query::Market {
                searches,
                not_checked,
            },
            reason,
        }
    }

    // the searches proposed and what a listing may not say, once each has something to look for; or why the order can't be
    // served
    fn searches(self) -> Result<(Vec<Search>, Vec<String>), String> {
        let (searches, caveats) = match self {
            OrderReading::Unservable { reason } => return Err(reason),
            OrderReading::Search { searches, caveats } => (searches, caveats),
        };

        if searches.is_empty() {
            return Err("The order was read as a search with nothing to look for.".to_owned());
        }

        if let Some(open) = searches.iter().find(|search| search.takes_all()) {
            return Err(format!(
                "The order was read as a search in {} with nothing to look for, so it would find everything there.",
                open.section().name()
            ));
        }

        Ok((searches, caveats))
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;
    use crate::search::{Emirate, Section};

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
                query: Query::Listings {
                    searches: vec![Search::new(
                        Section::Motors,
                        "toyota corolla",
                        Some(Aed::new(40000)),
                        Some(Emirate::Dubai)
                    )],
                    hot_until: datetime!(2026-12-15 10:00 UTC),
                },
                reason: "Watching Dubizzle for \"toyota corolla\" in Motors, up to 40,000 AED, in \
                         Dubai, for two days. Each search is read to its newest 1000 listings. A \
                         listing may not say the service history: that's yours to judge."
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
             or \"studio\" in Property for Rent, up to 60,000 AED a year, in Dubai, for two days. Each \
             search is read to its newest 1000 listings."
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
    fn a_search_for_nothing_in_particular_is_a_no() {
        let reading = OrderReading::Search {
            searches: vec![Search::new(Section::Classifieds, "  ", None, None)],
            caveats: Vec::new(),
        };

        let answer = reading.answer(None, datetime!(2026-12-13 10:00 UTC));

        assert_eq!(
            answer.reason(),
            "The order was read as a search in Classifieds with nothing to look for, so it would \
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

    #[test]
    fn a_market_is_told_of_everything_the_searches_list_whatever_they_cost() {
        let reading = OrderReading::Search {
            searches: vec![
                Search::new(
                    Section::Motors,
                    "tesla model 3",
                    Some(Aed::new(60000)),
                    Some(Emirate::Dubai),
                ),
                Search::new(
                    Section::Motors,
                    "Tesla  Model 3",
                    None,
                    Some(Emirate::Dubai),
                ),
            ],
            caveats: vec!["the year, which some listings don't say".to_owned()],
        };

        let answer = reading.market();

        assert_eq!(
            answer,
            Answer::Yes {
                query: Query::Market {
                    searches: vec![Search::new(Section::Motors, "tesla model 3", None, Some(Emirate::Dubai))],
                    not_checked: vec!["the year, which some listings don't say".to_owned()],
                },
                reason: "Telling the market of \"tesla model 3\" in Motors, in Dubai. Not checked: the year, which \
                         some listings don't say."
                    .to_owned(),
            }
        );
    }
}
