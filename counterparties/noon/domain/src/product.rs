use counterparty_domain::fingerprint::Fingerprint;
use std::collections::BTreeMap;

use crate::price::Aed;

// the broker takes a finding's title of this many bytes at most, and noon's titles run long
const HEADLINE_BYTES: usize = 300;

// noon's own number for a product: its page's address ends in it, and a variant is never one
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Sku(String);

impl Sku {
    pub fn new(sku: &str) -> Self {
        Self(sku.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

// noon's own number for an offer: one seller's price for one variant of a product
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferCode(String);

impl OfferCode {
    pub fn new(code: &str) -> Self {
        Self(code.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

// a product at the price of one of its offers: the one noon picked to list it by
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Product {
    sku: Sku,
    offer: OfferCode,
    slug: String,
    title: String,
    price: Aed,
}

impl Product {
    // a title is one line: breaks and runs of spaces read as one space
    pub fn new(sku: Sku, offer: OfferCode, slug: &str, title: &str, price: Aed) -> Self {
        Self {
            sku,
            offer,
            slug: slug.to_owned(),
            title: title.split_whitespace().collect::<Vec<_>>().join(" "),
            price,
        }
    }

    pub fn sku(&self) -> &Sku {
        &self.sku
    }

    pub fn offer(&self) -> &OfferCode {
        &self.offer
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn price(&self) -> Aed {
        self.price
    }

    // the words before a product's number are its page's, and noon answers the page for any of them
    pub fn url(&self) -> String {
        let slug = match self.slug.is_empty() {
            true => "-",
            false => &self.slug,
        };

        format!(
            "https://www.noon.com/uae-en/{slug}/{}/p/",
            self.sku.as_str()
        )
    }

    // all a search shows of it: while this stays the same its page needn't be opened again
    pub fn fingerprint(&self) -> Fingerprint {
        Fingerprint::new(
            "noon product 1",
            &[&self.item(), &self.title, &self.price.amount(), &self.url()],
        )
    }

    // a product at one price is one item to deliver: a price drop is delivered again, as another item
    pub fn item(&self) -> String {
        format!("noon:{}:{}", self.sku.as_str(), self.price.amount())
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

// an offer that can be bought now: a variant ("XXL", or nothing for a product that comes in one), its price, and
// what noon says of this offer alone ("Seller": "JDJGYL", "Stock": "2")
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    code: OfferCode,
    variant: String,
    price: Aed,
    details: BTreeMap<String, String>,
}

impl Offer {
    pub fn new(
        code: OfferCode,
        variant: &str,
        price: Aed,
        details: BTreeMap<String, String>,
    ) -> Self {
        Self {
            code,
            variant: variant.trim().to_owned(),
            price,
            details,
        }
    }
}

// a product's own answer, which is what a delivery carries: the title it states now, what it says of the product,
// what it lists by name ("Brand": "Beauenty"), its photos' addresses, and the offers that can be bought now, in
// noon's order. Its variants are sold apart, often by other sellers and at other prices
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductPage {
    title: String,
    description: String,
    details: BTreeMap<String, String>,
    photos: Vec<String>,
    offers: Vec<Offer>,
}

impl ProductPage {
    pub fn new(
        title: &str,
        description: &str,
        details: BTreeMap<String, String>,
        photos: Vec<String>,
        offers: Vec<Offer>,
    ) -> Self {
        Self {
            title: title.to_owned(),
            description: description.to_owned(),
            details,
            photos,
            offers,
        }
    }

    // the offer the product was listed by, or noon's first when that one is gone since. None when nothing of it
    // can be bought now
    pub fn offer(&self, listed: &Product) -> Option<&Offer> {
        self.offers.iter().find(|offer| offer.code == listed.offer).or_else(|| self.offers.first())
    }

    // the listed product as its page states it now, at the price of the offer given
    pub fn product(&self, listed: &Product, offer: &Offer) -> Product {
        Product::new(
            listed.sku.clone(),
            offer.code.clone(),
            &listed.slug,
            &self.title,
            offer.price,
        )
    }

    pub fn description(&self) -> &str {
        &self.description
    }

    // what an owner would judge by: what the page lists of the product, what noon says of the offer, and every
    // variant that can be bought with its price. The offer's own variant is only the one noon picked, so the
    // owner finds the one it wants among them all
    pub fn details(&self, offer: &Offer) -> BTreeMap<String, String> {
        let mut details = self.details.clone();
        details.extend(offer.details.clone());

        if offer.variant.is_empty() {
            return details;
        }

        let mut variants = Vec::<&Offer>::new();

        for other in std::iter::once(offer).chain(&self.offers) {
            if variants.iter().all(|seen| seen.variant != other.variant) {
                variants.push(other);
            }
        }

        let buyable = variants
            .iter()
            .map(|offer| format!("{} for {}", offer.variant, offer.price))
            .collect::<Vec<_>>()
            .join("; ");

        details.insert("Variant".to_owned(), offer.variant.clone());
        details.insert("Variants to buy".to_owned(), buyable);

        details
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
            Sku::new("Z34A2D5A0CF36C8702691Z"),
            OfferCode::new("offer-1"),
            "beauenty-gaming-chair",
            "Big  white\nlamp",
            Aed::new(1299, 0),
        );
        let long = Product::new(
            Sku::new("N53433297A"),
            OfferCode::new("offer-2"),
            "iphone-15",
            &"مصباح ".repeat(60),
            Aed::new(49, 95),
        );

        let cut = long.headline();

        assert_eq!(short.headline(), "Big white lamp, 1,299 AED");
        assert!(cut.len() <= 300);
        assert!(cut.ends_with("…, 49.95 AED"));
    }

    #[test]
    fn a_product_at_one_price_is_one_item_at_its_own_page() {
        let product = Product::new(
            Sku::new("Z3F3AF7371FDEB78AA650Z"),
            OfferCode::new("offer-1"),
            "nike-air-force-1",
            "Nike Air Force 1",
            Aed::new(549, 0),
        );

        assert_eq!(product.item(), "noon:Z3F3AF7371FDEB78AA650Z:549.00");
        assert_eq!(
            product.url(),
            "https://www.noon.com/uae-en/nike-air-force-1/Z3F3AF7371FDEB78AA650Z/p/"
        );
    }

    #[test]
    fn a_page_tells_the_offer_the_search_listed_and_every_variant_that_can_be_bought() {
        let offer = |code: &str, variant: &str, dirhams: u64, seller: &str| {
            Offer::new(
                OfferCode::new(code),
                variant,
                Aed::new(dirhams, 0),
                BTreeMap::from([("Seller".to_owned(), seller.to_owned())]),
            )
        };
        let page = ProductPage::new(
            "Big white shirt",
            "A shirt with long sleeves.",
            BTreeMap::from([("Brand".to_owned(), "John Doe".to_owned())]),
            Vec::new(),
            vec![
                offer("offer-1", "M", 90, "First seller"),
                offer("offer-2", "XXL", 80, "First seller"),
                offer("offer-3", "XXL", 70, "Second seller"),
            ],
        );

        // the search lists the second seller's XXL, and nothing has changed since
        let listed = Product::new(
            Sku::new("Z822CE21E8506783DE096Z"),
            OfferCode::new("offer-3"),
            "big-shirt",
            "Big shirt",
            Aed::new(70, 0),
        );
        let offer = page.offer(&listed).unwrap();

        let shown = page.product(&listed, offer);
        let details = page
            .details(offer)
            .into_iter()
            .map(|(name, value)| format!("{name}: {value}"))
            .collect::<Vec<_>>();

        assert_eq!(shown.headline(), "Big white shirt, 70 AED");
        assert_eq!(shown.url(), listed.url());
        assert_eq!(
            details,
            [
                "Brand: John Doe",
                "Seller: Second seller",
                "Variant: XXL",
                "Variants to buy: XXL for 70 AED; M for 90 AED",
            ]
        );
    }

    #[test]
    fn an_offer_gone_since_gives_way_to_noons_first_and_a_page_with_none_sells_nothing() {
        let listed = Product::new(
            Sku::new("Z34A2D5A0CF36C8702691Z"),
            OfferCode::new("offer-1"),
            "office-chair",
            "Big chair",
            Aed::new(100, 0),
        );
        let others = [("offer-2", 120), ("offer-3", 110)].map(|(code, dirhams)| {
            Offer::new(
                OfferCode::new(code),
                "",
                Aed::new(dirhams, 0),
                BTreeMap::new(),
            )
        });

        let page = |offers: Vec<Offer>| {
            ProductPage::new("Big chair", "", BTreeMap::new(), Vec::new(), offers)
        };
        let moved = page(others.to_vec());
        let sold_out = page(Vec::new());

        let offer = moved.offer(&listed).unwrap();

        assert_eq!(moved.product(&listed, offer).price(), Aed::new(120, 0));
        assert_eq!(moved.details(offer), BTreeMap::new());
        assert_eq!(sold_out.offer(&listed), None);
    }
}
