use std::collections::BTreeMap;
use std::fmt;

use time::OffsetDateTime;

// Dubizzle's own id for a listing, as its pages show it
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ListingId(String);

impl ListingId {
    pub fn new(id: &str) -> Self {
        Self(id.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

// a price in whole dirhams, as Dubizzle states every price
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Aed(u64);

impl Aed {
    pub fn new(dirhams: u64) -> Self {
        Self(dirhams)
    }

    pub fn value(self) -> u64 {
        self.0
    }
}

// 40,000 AED
impl fmt::Display for Aed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let digits = self.0.to_string();
        let grouped = digits
            .as_bytes()
            .rchunks(3)
            .rev()
            .map(|group| String::from_utf8_lossy(group).into_owned())
            .collect::<Vec<_>>();

        write!(f, "{} AED", grouped.join(","))
    }
}

// a listing as a search's page shows it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    id: ListingId,
    title: String,
    price: Option<Aed>,
    url: String,
    location: Option<String>,
    posted_at: Option<OffsetDateTime>,
}

impl Listing {
    // a title is one line: the breaks and runs of spaces a seller types read as one space
    pub fn new(id: ListingId, title: &str, price: Option<Aed>, url: &str) -> Self {
        Self {
            id,
            title: title.split_whitespace().collect::<Vec<_>>().join(" "),
            price,
            url: url.to_owned(),
            location: None,
            posted_at: None,
        }
    }

    pub fn with_location(self, location: &str) -> Self {
        Self {
            location: Some(location.to_owned()),
            ..self
        }
    }

    pub fn with_posted_at(self, posted_at: OffsetDateTime) -> Self {
        Self {
            posted_at: Some(posted_at),
            ..self
        }
    }

    pub fn id(&self) -> &ListingId {
        &self.id
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn price(&self) -> Option<Aed> {
        self.price
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn location(&self) -> Option<&str> {
        self.location.as_deref()
    }

    pub fn posted_at(&self) -> Option<OffsetDateTime> {
        self.posted_at
    }

    // a listing at one price is one item to deliver: a price drop is delivered again, as another item
    pub fn item(&self) -> String {
        match self.price {
            Some(price) => format!("dubizzle:{}:{}", self.id.as_str(), price.value()),
            None => format!("dubizzle:{}", self.id.as_str()),
        }
    }
}

// a listing's own page, which is what a delivery carries: the listing as the page states it now, its
// description, the details it lists by name ("Year": "2019", "Bedrooms": "2"), and its photos' addresses
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListingPage {
    listing: Listing,
    description: String,
    details: BTreeMap<String, String>,
    photos: Vec<String>,
}

impl ListingPage {
    pub fn new(
        listing: Listing,
        description: &str,
        details: BTreeMap<String, String>,
        photos: Vec<String>,
    ) -> Self {
        Self {
            listing,
            description: description.to_owned(),
            details,
            photos,
        }
    }

    pub fn listing(&self) -> &Listing {
        &self.listing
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
    fn a_price_is_written_in_groups_of_thousands() {
        let written = [7, 40000, 1250000].map(|dirhams| Aed::new(dirhams).to_string());

        assert_eq!(written, ["7 AED", "40,000 AED", "1,250,000 AED"]);
    }

    #[test]
    fn a_title_typed_over_lines_reads_as_one() {
        let stroller = Listing::new(
            ListingId::new("101"),
            "Title:\nBabyzen YOYO2  6+\r\n Excellent condition ",
            Some(Aed::new(900)),
            "https://uae.dubizzle.com/classified/101/",
        );

        assert_eq!(
            stroller.title(),
            "Title: Babyzen YOYO2 6+ Excellent condition"
        );
    }

    #[test]
    fn a_listing_at_another_price_is_another_item() {
        let listing = |price: u64| {
            Listing::new(
                ListingId::new("101"),
                "Grey corner sofa",
                Some(Aed::new(price)),
                "https://uae.dubizzle.com/classified/101",
            )
        };

        assert_eq!(
            [listing(900).item(), listing(700).item()],
            ["dubizzle:101:900", "dubizzle:101:700"]
        );
    }
}
