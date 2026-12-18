use std::collections::BTreeMap;

use crate::price::Aed;
use crate::product::{Product, Sku};

// what one order was told of: each product, at the price its last delivery stated
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Told {
    prices: BTreeMap<Sku, Aed>,
}

impl Told {
    pub fn new() -> Self {
        Self::default()
    }

    // a product is news once, and again each time it is clearly cheaper than it was told
    pub fn is_news(&self, product: &Product) -> bool {
        match self.prices.get(product.sku()) {
            Some(told) => product.price().undercuts(*told),
            None => true,
        }
    }

    pub fn tell(&mut self, product: &Product) {
        self.prices.insert(product.sku().clone(), product.price());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::product::OfferCode;

    #[test]
    fn a_product_is_news_once_and_again_only_when_clearly_cheaper_than_it_was_told() {
        let mut told = Told::new();

        // each price the chair is seen at, in turn
        let news = [100, 100, 98, 130, 100, 95, 91, 90].map(|dirhams| {
            let chair = Product::new(
                Sku::new("Z34A2D5A0CF36C8702691Z"),
                OfferCode::new("offer-1"),
                "office-chair",
                "Big office chair",
                Aed::new(dirhams, 0),
            );
            let is_news = told.is_news(&chair);

            if is_news {
                told.tell(&chair);
            }

            is_news
        });

        assert_eq!(news, [true, false, false, false, false, true, false, true]);
    }
}
