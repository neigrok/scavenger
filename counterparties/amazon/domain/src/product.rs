use counterparty_domain::fingerprint::Fingerprint;
use std::collections::BTreeMap;

use crate::price::Aed;

// the broker takes a finding's title of this many bytes at most, and Amazon's titles run long
const HEADLINE_BYTES: usize = 300;

// Amazon's own number for a product, which is also its page's address
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Asin(String);

impl Asin {
    pub fn new(asin: &str) -> Self {
        Self(asin.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn url(&self) -> String {
        format!("https://www.amazon.ae/dp/{}", self.0)
    }
}

// a product on offer, at what it costs now: one that can't be bought now has no price, and is no product here
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Product {
    asin: Asin,
    title: String,
    price: Aed,
}

impl Product {
    // a title is one line: breaks and runs of spaces read as one space
    pub fn new(asin: Asin, title: &str, price: Aed) -> Self {
        Self {
            asin,
            title: title.split_whitespace().collect::<Vec<_>>().join(" "),
            price,
        }
    }

    pub fn asin(&self) -> &Asin {
        &self.asin
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn price(&self) -> Aed {
        self.price
    }

    // all a search shows of it: while this stays the same its page needn't be opened again
    pub fn fingerprint(&self) -> Fingerprint {
        Fingerprint::new(
            "amazon product 1",
            &[&self.item(), &self.title, &self.price.amount()],
        )
    }

    // a product at one price is one item to deliver: a price drop is delivered again, as another item
    pub fn item(&self) -> String {
        format!("amazon:{}:{}", self.asin.as_str(), self.price.amount())
    }

    // its title and price on one line: a long title is cut, never the price
    pub fn headline(&self) -> String {
        let price = format!(", {}", self.price);
        let room = HEADLINE_BYTES.saturating_sub(price.len());

        if self.title.len() <= room {
            return format!("{}{price}", self.title);
        }

        let cut = self.title.floor_char_boundary(room.saturating_sub("…".len()));

        format!("{}…{price}", self.title[..cut].trim_end())
    }
}

// a product's own page, which is what a delivery carries: the title and price it states now, what it says of
// the product, what it lists by name ("Brand": "Sony", "Sold by": "Amazon.ae"), and its photos' addresses
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductPage {
    title: String,
    price: Aed,
    description: String,
    details: BTreeMap<String, String>,
    photos: Vec<String>,
}

impl ProductPage {
    pub fn new(
        title: &str,
        price: Aed,
        description: &str,
        details: BTreeMap<String, String>,
        photos: Vec<String>,
    ) -> Self {
        Self {
            title: title.to_owned(),
            price,
            description: description.to_owned(),
            details,
            photos,
        }
    }

    // the product whose page this is, as the page states it
    pub fn product(&self, asin: &Asin) -> Product {
        Product::new(asin.clone(), &self.title, self.price)
    }

    pub fn description(&self) -> &str {
        &self.description
    }

    pub fn details(&self) -> &BTreeMap<String, String> {
        &self.details
    }

    pub fn photos(&self) -> &[String] {
        &self.photos
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_title_is_cut_to_the_brokers_limit_and_keeps_its_price() {
        let short = Product::new(
            Asin::new("B000000001"),
            "Big  white\nlamp",
            Aed::new(1299, 0),
        );
        let long = Product::new(
            Asin::new("B000000002"),
            &"مصباح ".repeat(60),
            Aed::new(49, 95),
        );

        let cut = long.headline();

        assert_eq!(short.headline(), "Big white lamp, 1,299 AED");
        assert!(cut.len() <= 300);
        assert!(cut.ends_with("…, 49.95 AED"));
    }
}
