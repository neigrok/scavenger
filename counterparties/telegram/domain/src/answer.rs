use std::collections::BTreeSet;

use counterparty_domain::answer::Answer;

use crate::category::Category;
use crate::chat::Chat;
use crate::money::Price;
use crate::query::{Asked, Phrase, Query, joined};
use crate::reading::OrderReading;

pub const REASON_BYTES: usize = 2000;

impl OrderReading {
    // the reading is a proposal: it is a yes only once its query narrows the chats to something
    pub fn answer(self, budget: Option<Price>, chats: &[Chat]) -> Answer<Asked> {
        let (query, caveats) = match self.query(budget) {
            Ok(read) => read,
            Err(reason) => return Answer::No { reason },
        };

        let watched = chats.iter().map(|chat| format!("@{}", chat.username())).collect::<Vec<_>>();
        let mut reason = format!(
            "Watching {} for {}",
            joined(&watched, "and"),
            query.describe()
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

        Answer::Yes {
            query: Asked::Posts(query),
            reason: cut(reason),
        }
    }

    // a market order names no price: whatever a post asks, it is in the market. What the posts may not say, they
    // can't be checked for
    pub fn market(self, chats: &[Chat]) -> Answer<Asked> {
        let (query, not_checked) = match self.query(None) {
            Ok((query, not_checked)) => (query.without_max_price(), not_checked),
            Err(reason) => return Answer::No { reason },
        };

        let watched = chats.iter().map(|chat| format!("@{}", chat.username())).collect::<Vec<_>>();
        let mut reason = format!(
            "Telling the market of {} on {}.",
            query.describe(),
            joined(&watched, "and")
        );

        if !not_checked.is_empty() {
            reason.push_str(&format!(" Not checked: {}.", not_checked.join("; ")));
        }

        Answer::Yes {
            query: Asked::Market { query, not_checked },
            reason: cut(reason),
        }
    }

    // the query and what a post may not say, once the reading narrows the chats to something; or why it doesn't.
    // The order's budget is the owner's own number: it stands over one read from the text
    fn query(self, budget: Option<Price>) -> Result<(Query, Vec<String>), String> {
        let (categories, words, max_price, caveats) = match self {
            OrderReading::Unservable { reason } => return Err(reason),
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
            return Err(
                "the order was read as a search in no category, so nothing could match it"
                    .to_owned(),
            );
        }

        if phrases.is_empty() && categories.contains(&Category::Other) {
            return Err(
                "the order was read with no words to look for, so it would match anything \
                        the chats sell"
                    .to_owned(),
            );
        }

        Ok((
            Query::new(categories, phrases, budget.or(max_price)),
            caveats,
        ))
    }
}

// a reason the broker takes: cut at a character's boundary within its bytes
fn cut(mut reason: String) -> String {
    let mut at = reason.len().min(REASON_BYTES);

    while !reason.is_char_boundary(at) {
        at -= 1;
    }

    reason.truncate(at);

    reason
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
        let answer = sofas(None, &["the fabric"]).answer(Some(aed(500)), &chats());

        assert_eq!(
            answer.reason(),
            "Watching @fleamarket for \"sofa\" or \"corner couch\" in furniture, up to 500 AED. \
             A post may not say the fabric: that's yours to judge."
        );
    }

    #[test]
    fn the_order_s_budget_stands_over_a_price_read_from_its_text() {
        let answer = sofas(Some(aed(900)), &[]).answer(Some(aed(500)), &chats());

        assert_eq!(
            answer.query(),
            Some(&Asked::Posts(Query::new(
                BTreeSet::from([Category::Furniture]),
                vec![Phrase::new("sofa"), Phrase::new("corner couch")],
                Some(aed(500))
            )))
        );
    }

    #[test]
    fn a_market_is_told_at_any_price_and_says_what_the_posts_may_not() {
        let answer = sofas(Some(aed(900)), &["the fabric"]).market(&chats());

        assert_eq!(
            answer,
            Answer::Yes {
                query: Asked::Market {
                    query: Query::new(
                        BTreeSet::from([Category::Furniture]),
                        vec![Phrase::new("sofa"), Phrase::new("corner couch")],
                        None
                    ),
                    not_checked: vec!["the fabric".to_owned()],
                },
                reason: "Telling the market of \"sofa\" or \"corner couch\" in furniture on @fleamarket. \
                         Not checked: the fabric."
                    .to_owned(),
            }
        );
    }

    #[test]
    fn a_search_that_narrows_nothing_is_a_no() {
        let anything = OrderReading::Search {
            categories: vec![Category::Other],
            words: vec!["  ".to_owned()],
            max_price: None,
            caveats: Vec::new(),
        };

        let answer = anything.answer(None, &chats());

        assert_eq!(answer.query(), None);
        assert_eq!(
            answer.reason(),
            "the order was read with no words to look for, so it would match anything the chats sell"
        );
    }
}
