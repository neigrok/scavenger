use crate::price::Aed;
use crate::product::Product;

// noon ranks what it lists by how well it fits the words, and fills the page whether or not it has that many that
// do: past this many, products fit them less and less
const TAKEN: usize = 20;

// one search on noon, as its own search box and price filter run it
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Search {
    words: String,
    max_price: Option<Aed>,
}

impl Search {
    // words differing only in case or spacing are one search, so two orders asking alike share it
    pub fn new(words: &str, max_price: Option<Aed>) -> Self {
        Self {
            words: words.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase(),
            max_price,
        }
    }

    pub fn words(&self) -> &str {
        &self.words
    }

    pub fn max_price(&self) -> Option<Aed> {
        self.max_price
    }

    // the same search, costing no more than the budget: its own price stands where it is lower
    pub fn within(self, budget: Aed) -> Self {
        let max_price = self.max_price.map_or(budget, |max_price| max_price.min(budget));

        Self {
            max_price: Some(max_price),
            ..self
        }
    }

    pub fn admits(&self, product: &Product) -> bool {
        self.max_price.is_none_or(|max_price| product.price() <= max_price)
    }

    // what is taken of the products noon lists, best fit first: the first few that cost no more than its most
    pub fn best<'a>(&self, listed: &'a [Product]) -> Vec<&'a Product> {
        listed.iter().filter(|product| self.admits(product)).take(TAKEN).collect()
    }

    // "floor lamp", up to 200 AED
    pub fn describe(&self) -> String {
        match self.max_price {
            Some(max_price) => format!("\"{}\", up to {max_price}", self.words),
            None => format!("\"{}\"", self.words),
        }
    }
}

// what an order answered yes is looked for with, for as long as it is active
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    searches: Vec<Search>,
}

impl Query {
    pub fn new(searches: Vec<Search>) -> Self {
        Self { searches }
    }

    pub fn searches(&self) -> &[Search] {
        &self.searches
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::product::{OfferCode, Sku};

    #[test]
    fn a_search_takes_the_twenty_best_fits_that_are_within_its_price() {
        let search = Search::new("office chair", Some(Aed::new(200, 0)));

        // the best fit of all is too dear, and the rest are cheaper the worse they fit
        let listed = (0..30)
            .map(|rank| {
                Product::new(
                    Sku::new(&format!("N{rank:08}A")),
                    OfferCode::new("offer-1"),
                    "big-chair",
                    "Big chair",
                    Aed::new(201 - rank, 0),
                )
            })
            .collect::<Vec<_>>();

        let taken = search.best(&listed);

        assert_eq!(taken, listed[1..=20].iter().collect::<Vec<_>>());
    }
}
