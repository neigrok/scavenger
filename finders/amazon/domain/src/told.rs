use std::collections::BTreeMap;

use crate::price::Aed;
use crate::product::{Asin, Product};

// what one order was told of: each product, at the price its last delivery stated
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Told {
    prices: BTreeMap<Asin, Aed>,
}

impl Told {
    pub fn new() -> Self {
        Self::default()
    }

    // a product is news once, and again each time it is clearly cheaper than it was told
    pub fn is_news(&self, product: &Product) -> bool {
        match self.prices.get(product.asin()) {
            Some(told) => product.price().undercuts(*told),
            None => true,
        }
    }

    pub fn tell(&mut self, product: &Product) {
        self.prices.insert(product.asin().clone(), product.price());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_product_is_news_once_and_again_only_when_clearly_cheaper_than_it_was_told() {
        let mut told = Told::new();

        // each price the lamp is seen at, in turn
        let news = [100, 100, 98, 130, 100, 95, 91, 90].map(|dirhams| {
            let lamp = Product::new(
                Asin::new("B000000001"),
                "Big white lamp",
                Aed::new(dirhams, 0),
            );
            let is_news = told.is_news(&lamp);

            if is_news {
                told.tell(&lamp);
            }

            is_news
        });

        assert_eq!(news, [true, false, false, false, false, true, false, true]);
    }
}
