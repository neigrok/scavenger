use crate::price::Aed;
use crate::product::Product;

// one search on Amazon, as its own search box and price filter run it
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
