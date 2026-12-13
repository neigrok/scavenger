use std::collections::BTreeSet;

use crate::category::Category;
use crate::chat::Chat;
use crate::money::Price;
use crate::query::{Phrase, Query};
use crate::reading::OrderReading;

pub const REASON_BYTES: usize = 2000;

// the finder's word on an order: a yes carries the query its ads are matched with from then on
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes { query: Query, reason: String },
    No { reason: String },
}

impl Answer {
    // the reading is a proposal: an answer is a yes only once its query narrows the chats to something
    pub fn new(reading: OrderReading, budget: Option<Price>, chats: &[Chat]) -> Self {
        let (categories, words, max_price, caveats) = match reading {
            OrderReading::Unservable { reason } => return Answer::No { reason },
            OrderReading::Search {
                categories,
                words,
                max_price,
                caveats,
            } => (categories, words, max_price, caveats),
        };

        let categories = categories.into_iter().collect::<BTreeSet<_>>();
        let phrases = words
            .iter()
            .map(|word| Phrase::new(word))
            .filter(|phrase| !phrase.is_empty())
            .collect::<Vec<_>>();

        if categories.is_empty() {
            return Answer::No {
                reason: "the order was read as a search in no category, so nothing could match it"
                    .to_owned(),
            };
        }

        if phrases.is_empty() && categories.contains(&Category::Other) {
            return Answer::No {
                reason: "the order was read with no words to look for, so it would match anything \
                         the chats sell"
                    .to_owned(),
            };
        }

        // the order's budget is the seeker's own number: it stands over one read from the text
        let query = Query::new(categories, phrases, budget.or(max_price));
        let watched = chats.iter().map(|chat| format!("@{}", chat.username())).collect::<Vec<_>>();
        let quoted = query
            .phrases()
            .iter()
            .map(|phrase| format!("\"{}\"", phrase.text()))
            .collect::<Vec<_>>();
        let sections = query
            .categories()
            .iter()
            .map(|category| category.slug().replace('-', " "))
            .collect::<Vec<_>>();

        let looked_for = match quoted.is_empty() {
            true => "anything".to_owned(),
            false => joined(&quoted, "or"),
        };

        let mut reason = format!(
            "Watching {} for {looked_for} in {}",
            joined(&watched, "and"),
            joined(&sections, "or")
        );

        if let Some(max_price) = query.max_price() {
            reason.push_str(&format!(", up to {max_price}"));
        }

        reason.push('.');

        if !caveats.is_empty() {
            let close = if caveats.len() == 1 {
                "that's"
            } else {
                "those are"
            };

            reason.push_str(&format!(
                " A post may not say {}: {close} yours to judge.",
                joined(&caveats, "or")
            ));
        }

        let mut cut = reason.len().min(REASON_BYTES);

        while !reason.is_char_boundary(cut) {
            cut -= 1;
        }

        reason.truncate(cut);

        Answer::Yes { query, reason }
    }

    pub fn reason(&self) -> &str {
        match self {
            Answer::Yes { reason, .. } | Answer::No { reason } => reason,
        }
    }

    pub fn query(&self) -> Option<&Query> {
        match self {
            Answer::Yes { query, .. } => Some(query),
            Answer::No { .. } => None,
        }
    }
}

// "a, b or c"
fn joined(items: &[String], last: &str) -> String {
    match items {
        [] => String::new(),
        [only] => only.clone(),
        [rest @ .., final_item] => format!("{} {last} {final_item}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::ChatId;
    use crate::money::Currency;

    fn chats() -> Vec<Chat> {
        vec![Chat::new(ChatId::new(1), "@fleamarket", "Flea market")]
    }

    fn aed(amount: u64) -> Price {
        Price::new(amount, Currency::new("AED").unwrap())
    }

    fn sofas(max_price: Option<Price>, caveats: &[&str]) -> OrderReading {
        OrderReading::Search {
            categories: vec![Category::Furniture],
            words: vec!["Sofa".to_owned(), "corner couch".to_owned()],
            max_price,
            caveats: caveats.iter().map(|caveat| (*caveat).to_owned()).collect(),
        }
    }

    #[test]
    fn a_yes_names_the_chats_the_words_and_what_the_posts_may_not_say() {
        let answer = Answer::new(sofas(None, &["the fabric"]), Some(aed(500)), &chats());

        assert_eq!(
            answer.reason(),
            "Watching @fleamarket for \"sofa\" or \"corner couch\" in furniture, up to 500 AED. \
             A post may not say the fabric: that's yours to judge."
        );
    }

    #[test]
    fn the_order_s_budget_stands_over_a_price_read_from_its_text() {
        let answer = Answer::new(sofas(Some(aed(900)), &[]), Some(aed(500)), &chats());

        assert_eq!(answer.query().unwrap().max_price(), Some(&aed(500)));
    }

    #[test]
    fn a_search_that_narrows_nothing_is_a_no() {
        let anything = OrderReading::Search {
            categories: vec![Category::Other],
            words: vec!["  ".to_owned()],
            max_price: None,
            caveats: Vec::new(),
        };

        let answer = Answer::new(anything, None, &chats());

        assert_eq!(answer.query(), None);
        assert_eq!(
            answer.reason(),
            "the order was read with no words to look for, so it would match anything the chats sell"
        );
    }
}
