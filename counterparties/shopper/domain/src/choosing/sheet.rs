use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use crate::buying::value::{Value, Variable};
use crate::listing::{Listing, ListingNumber};

// a table that can be asked with a query: every offer of a purchase, or what a query of them found
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sheet {
    columns: Vec<String>,
    rows: Vec<Vec<Option<Value>>>,
}

impl Sheet {
    const NUMBER: &'static str = "number";
    // what every offer has, before what it says of itself
    const OWN: [&'static str; 6] = [Self::NUMBER, "title", "source", "url", "price", "currency"];
    const MOST_SAID: usize = 1000;

    pub fn new(columns: Vec<String>, rows: Vec<Vec<Option<Value>>>) -> Self {
        Self { columns, rows }
    }

    // a row an offer, and a column for each thing any of them says of itself, the most often said first. What an offer
    // doesn't say is left empty
    pub fn offers(listings: &[Listing]) -> Self {
        let mut said = BTreeMap::<&Variable, usize>::new();
        for variable in listings.iter().flat_map(|listing| listing.offer().attributes().keys()) {
            *said.entry(variable).or_default() += 1;
        }
        let mut said = said.into_iter().collect::<Vec<_>>();
        said.sort_by_key(|(_, offers)| Reverse(*offers));
        said.truncate(Self::MOST_SAID);

        let own = Self::OWN.map(str::to_owned);
        let columns =
            own.into_iter().chain(said.iter().map(|(variable, _)| Self::column(variable)));
        let rows = listings.iter().map(|listing| {
            let price = listing.offer().price();
            let own = [
                Some(Value::number(f64::from(listing.number().value()))),
                Some(Value::text(listing.title())),
                Some(Value::text(listing.counterparty().as_str())),
                listing.url().map(Value::text),
                price.map(|price| Value::Number(price.amount())),
                price.map(|price| Value::text(price.currency().as_str())),
            ];
            let attributes = listing.offer().attributes();
            let said = said.iter().map(|(variable, _)| attributes.get(variable).cloned());

            own.into_iter().chain(said).collect()
        });

        Self::new(columns.collect(), rows.collect())
    }

    // a name that needs no quotes in a query, and isn't taken by what every offer has
    fn column(variable: &Variable) -> String {
        let name = variable.as_str();
        let is_numbered = name.starts_with(|letter: char| letter.is_ascii_digit());

        match Self::OWN.contains(&name) || is_numbered {
            true => format!("said_{name}"),
            false => name.to_owned(),
        }
    }

    pub fn columns(&self) -> &[String] {
        &self.columns
    }

    pub fn rows(&self) -> &[Vec<Option<Value>>] {
        &self.rows
    }

    // the offers its rows are of; none when it has no column for their numbers
    pub fn numbers(&self) -> Option<BTreeSet<ListingNumber>> {
        let index = self.columns.iter().position(|column| column == Self::NUMBER)?;
        let numbers = self.rows.iter().filter_map(|row| row[index].as_ref()?.as_number());

        Some(numbers.map(|number| ListingNumber::new(number.value() as u32)).collect())
    }

    // each column, how many rows fill it and with what, so a query can be written without a look at the rows
    pub fn columns_in_words(&self) -> String {
        const TOLD_WHOLE: usize = 90;

        let told = self.columns.iter().enumerate().take(TOLD_WHOLE).map(|(index, column)| {
            let filled = self.rows.iter().filter_map(|row| row[index].as_ref()).collect::<Vec<_>>();

            format!("{column} ({}): {}", filled.len(), values_in_words(&filled))
        });
        let told = told.collect::<Vec<_>>().join("\n");

        match self.columns.get(TOLD_WHOLE..) {
            None | Some([]) => told,
            Some(rest) => format!("{told}\nSaid of fewer: {}", rest.join(", ")),
        }
    }

    pub fn words(&self) -> String {
        const MOST_ROWS: usize = 40;
        const MOST_LETTERS: usize = 12_000;

        let line = |row: &Vec<Option<Value>>| {
            let cells = row.iter().map(|cell| match cell {
                Some(value) => value.to_string().split_whitespace().collect::<Vec<_>>().join(" "),
                None => String::new(),
            });

            cells.collect::<Vec<_>>().join(" | ")
        };

        let mut told = self.columns.join(" | ");
        let mut shown = 0;
        for row in self.rows.iter().take(MOST_ROWS) {
            let line = line(row);
            if told.chars().count() + line.chars().count() > MOST_LETTERS {
                break;
            }
            told.push('\n');
            told.push_str(&line);
            shown += 1;
        }

        match self.rows.len() {
            0 => format!("{told}\n(no rows)"),
            all if shown < all => format!(
                "{told}\n({shown} of {all} rows are shown: ask for fewer columns or a narrower set to see the rest)"
            ),
            _ => told,
        }
    }
}

// the smallest, the middle and the largest of figures, and of anything else its commonest values
fn values_in_words(values: &[&Value]) -> String {
    const MOST_VALUES: usize = 6;
    const LONGEST: usize = 30;

    let mut figures = values.iter().filter_map(|value| value.as_number()).collect::<Vec<_>>();
    figures.sort();
    let figures = match figures.as_slice() {
        [] => None,
        [least, .., most] => {
            let middle = figures[figures.len() / 2];

            Some(format!("{least} to {most}, middle {middle}"))
        }
        [only] => Some(only.to_string()),
    };

    let mut counts = BTreeMap::<&Value, usize>::new();
    for value in values.iter().filter(|value| value.as_number().is_none()) {
        *counts.entry(value).or_default() += 1;
    }
    let mut counts = counts.into_iter().collect::<Vec<_>>();
    counts.sort_by_key(|(_, count)| Reverse(*count));

    let more = counts.len().saturating_sub(MOST_VALUES);
    let commonest = counts.iter().take(MOST_VALUES).map(|(value, count)| match value {
        Value::Flag(true) => format!("1 ×{count}"),
        Value::Flag(false) => format!("0 ×{count}"),
        Value::Number(_) | Value::Text(_) => {
            let value = value.to_string().chars().take(LONGEST).collect::<String>();
            format!("{value} ×{count}")
        }
    });
    let more = (more > 0).then(|| format!("{more} more"));

    figures.into_iter().chain(commonest).chain(more).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::buying::offer::{Currency, Money, Offer};
    use crate::buying::value::Number;
    use crate::listing::{FindingPlace, ItemId};
    use crate::search::{CounterpartyId, OrderId};
    use crate::task::TaskId;

    fn listing(number: u32, title: &str, price: Option<f64>, said: &[(&str, Value)]) -> Listing {
        let shop = CounterpartyId::new("big-shop");
        let place = FindingPlace::new(OrderId::new(Uuid::from_u128(1)), u64::from(number));
        let price = price.map(|price| Money::new(Number::new(price), Currency::new("AED")));
        let said = said.iter().map(|(name, value)| (Variable::new(name), value.clone()));

        Listing::new(
            TaskId::new(Uuid::from_u128(2)),
            ListingNumber::new(number),
            ItemId::found(&shop, None, place),
            shop,
            place,
            title,
            None,
        )
        .with_offer(Offer::new(price, said.collect()))
    }

    #[test]
    fn offers_are_rows_with_a_column_for_all_any_of_them_says_and_gaps_left_empty() {
        let sheet = Sheet::offers(&[
            listing(
                1,
                "Blue sofa",
                Some(1000.0),
                &[
                    ("seats", Value::number(3.0)),
                    ("fabric", Value::text("wool")),
                    ("3 year warranty", Value::Flag(true)),
                ],
            ),
            listing(
                2,
                "Red | sofa",
                None,
                &[("seats", Value::number(2.0)), ("Price", Value::text("ask"))],
            ),
        ]);

        assert_eq!(
            sheet.words(),
            "number | title | source | url | price | currency | seats | said_3_year_warranty | fabric | said_price\n\
             1 | Blue sofa | big-shop |  | 1000 | AED | 3 | yes | wool | \n\
             2 | Red | sofa | big-shop |  |  |  | 2 |  |  | ask"
        );
        assert_eq!(
            sheet.columns_in_words(),
            "number (2): 1 to 2, middle 2\n\
             title (2): Blue sofa ×1, Red | sofa ×1\n\
             source (2): big-shop ×2\n\
             url (0): \n\
             price (1): 1000\n\
             currency (1): AED ×1\n\
             seats (2): 2 to 3, middle 3\n\
             said_3_year_warranty (1): 1 ×1\n\
             fabric (1): wool ×1\n\
             said_price (1): ask ×1"
        );
    }

    #[test]
    fn a_long_answer_is_cut_with_what_was_left_out_and_tells_whose_rows_they_are() {
        let rows = (1..=50).map(|number| vec![Some(Value::number(f64::from(number)))]);
        let found = Sheet::new(vec!["number".to_owned()], rows.collect());
        let nameless = Sheet::new(vec!["title".to_owned()], Vec::new());

        assert!(found.words().ends_with(
            "\n40\n(40 of 50 rows are shown: ask for fewer columns or a narrower set to see the rest)"
        ));
        assert_eq!(found.numbers().unwrap().len(), 50);
        assert_eq!(nameless.words(), "title\n(no rows)");
        assert_eq!(nameless.numbers(), None);
    }
}
