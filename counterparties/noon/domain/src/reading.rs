use std::collections::BTreeSet;

use counterparty_domain::answer::Answer;

use crate::price::Aed;
use crate::search::{Query, Search};

// what the model read an order as: the searches that would find it on noon, and what a product's page may not
// say about it
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OrderReading {
    Search {
        searches: Vec<Search>,
        caveats: Vec<String>,
    },
    Unservable {
        reason: String,
    },
}

impl OrderReading {
    // the reading is a proposal: it is a yes only once every search has words to type, and no search goes past
    // the order's budget
    pub fn answer(self, budget: Option<Aed>) -> Answer<Query> {
        let (searches, caveats) = match self {
            OrderReading::Unservable { reason } => return Answer::No { reason },
            OrderReading::Search { searches, caveats } => (searches, caveats),
        };

        if searches.is_empty() || searches.iter().any(|search| search.words().is_empty()) {
            return Answer::No {
                reason: "The order was read as a search with no words to type, so it would find \
                         anything noon sells."
                    .to_owned(),
            };
        }

        let searches = searches
            .into_iter()
            .map(|search| match budget {
                Some(budget) => search.within(budget),
                None => search,
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();

        let described = searches.iter().map(Search::describe).collect::<Vec<_>>();
        let mut reason = format!(
            "Watching noon.com for {}, until the order ends.",
            described.join("; or ")
        );

        if !caveats.is_empty() {
            let close = match caveats.len() {
                1 => "that's",
                _ => "those are",
            };

            reason.push_str(&format!(
                " A product's page may not say {}: {close} yours to judge.",
                caveats.join(" or ")
            ));
        }

        Answer::Yes {
            query: Query::new(searches),
            reason,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_order_is_watched_by_each_search_once_within_its_budget() {
        let reading = OrderReading::Search {
            searches: vec![
                Search::new("Floor  LAMP", Some(Aed::new(300, 0))),
                Search::new("floor lamp", None),
                Search::new("table lamp", Some(Aed::new(100, 0))),
            ],
            caveats: vec!["how warm its light is".to_owned()],
        };

        let answer = reading.answer(Some(Aed::new(199, 50)));

        assert_eq!(
            answer,
            Answer::Yes {
                query: Query::new(vec![
                    Search::new("floor lamp", Some(Aed::new(199, 50))),
                    Search::new("table lamp", Some(Aed::new(100, 0))),
                ]),
                reason:
                    "Watching noon.com for \"floor lamp\", up to 199.50 AED; or \"table lamp\", up to \
                         100 AED, until the order ends. A product's page may not say how warm its light \
                         is: that's yours to judge."
                        .to_owned(),
            }
        );
    }

    #[test]
    fn a_price_read_from_the_order_stands_when_it_names_no_budget() {
        let reading = OrderReading::Search {
            searches: vec![
                Search::new("floor lamp", Some(Aed::new(300, 0))),
                Search::new("table lamp", None),
            ],
            caveats: Vec::new(),
        };

        assert_eq!(
            reading.answer(None).reason(),
            "Watching noon.com for \"floor lamp\", up to 300 AED; or \"table lamp\", until the order ends."
        );
    }

    #[test]
    fn a_search_with_no_words_is_a_no_and_an_unservable_order_keeps_the_readers_words() {
        let wordless = OrderReading::Search {
            searches: vec![Search::new("floor lamp", None), Search::new("  ", None)],
            caveats: Vec::new(),
        };
        let market = OrderReading::Unservable {
            reason: "noon doesn't sell homes.".to_owned(),
        };

        assert_eq!(
            [wordless.answer(None), market.answer(None)],
            [
                Answer::No {
                    reason:
                        "The order was read as a search with no words to type, so it would find \
                             anything noon sells."
                            .to_owned()
                },
                Answer::No {
                    reason: "noon doesn't sell homes.".to_owned()
                },
            ]
        );
    }
}
