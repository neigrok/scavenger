use std::collections::BTreeMap;
use std::fmt;

use counterparty_domain::fingerprint::Fingerprint;
use time::{Date, Month, OffsetDateTime};

use crate::search::Section;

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
        write!(f, "{} AED", Grouped::new(self.0))
    }
}

// a number written by its thousands: 40,000
pub struct Grouped(u64);

impl Grouped {
    pub fn new(number: u64) -> Self {
        Self(number)
    }
}

impl fmt::Display for Grouped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let digits = self.0.to_string();
        let grouped = digits
            .as_bytes()
            .rchunks(3)
            .rev()
            .map(|group| String::from_utf8_lossy(group).into_owned())
            .collect::<Vec<_>>();

        write!(f, "{}", grouped.join(","))
    }
}

// a rental car's rates, those its seller shows: its rent for a day, a week and a month
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rates {
    day: Option<Aed>,
    week: Option<Aed>,
    month: Option<Aed>,
}

impl Rates {
    pub fn new(day: Option<Aed>, week: Option<Aed>, month: Option<Aed>) -> Self {
        Self { day, week, month }
    }

    // its rent for a month: the month's rate, or else four weeks or thirty days of a shorter one
    pub fn month(self) -> Option<Aed> {
        let weeks = self.week.map(|week| Aed::new(week.value().saturating_mul(4)));
        let days = self.day.map(|day| Aed::new(day.value().saturating_mul(30)));

        self.month.or(weeks).or(days)
    }

    // 700 AED a week · 2,000 AED a month
    pub fn describe(self) -> String {
        [
            (self.day, "a day"),
            (self.week, "a week"),
            (self.month, "a month"),
        ]
        .into_iter()
        .filter_map(|(rent, period)| rent.map(|rent| format!("{rent} {period}")))
        .collect::<Vec<_>>()
        .join(" · ")
    }
}

// a listing as a search's page shows it, with the particulars it lists that move a price: 2019 · 160000 km · GCC Specs
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    id: ListingId,
    title: String,
    price: Option<Aed>,
    url: String,
    location: Option<String>,
    posted_at: Option<OffsetDateTime>,
    particulars: Vec<String>,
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
            particulars: Vec::new(),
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

    pub fn with_particulars(self, particulars: Vec<String>) -> Self {
        Self {
            particulars,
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

    // the day it was first put up, which its address keeps when it is put up again: …/yaris/2026/11/18/…
    pub fn first_posted_on(&self) -> Option<Date> {
        let parts = self.url.split('/').collect::<Vec<_>>();

        parts.windows(3).find_map(|parts| {
            let [year, month, day] = parts else {
                return None;
            };
            let year = year.parse().ok().filter(|year| (2000..2100).contains(year))?;
            let month = Month::try_from(month.parse::<u8>().ok()?).ok()?;

            Date::from_calendar_date(year, month, day.parse().ok()?).ok()
        })
    }

    pub fn particulars(&self) -> &[String] {
        &self.particulars
    }

    // all a search shows of it: while this stays the same its page needn't be opened again. What only the page says, such
    // as its description, may change unseen until something here does
    pub fn fingerprint(&self, section: Section) -> Fingerprint {
        let price = self.price.map(|price| price.value().to_string()).unwrap_or_default();
        let posted_at = self.posted_at.map(|at| at.unix_timestamp().to_string());
        let particulars = self.particulars.join("\n");

        Fingerprint::new(
            "dubizzle listing 2",
            &[
                section.name(),
                self.id.as_str(),
                &self.title,
                &price,
                &self.url,
                self.location().unwrap_or_default(),
                &posted_at.unwrap_or_default(),
                &particulars,
            ],
        )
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
    // the business that sells it; none for a person's own thing
    seller: Option<String>,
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
            seller: None,
        }
    }

    pub fn with_seller(self, seller: Option<&str>) -> Self {
        Self {
            seller: seller.map(str::to_owned),
            ..self
        }
    }

    pub fn seller(&self) -> Option<&str> {
        self.seller.as_deref()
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
    fn a_rental_cars_month_is_its_monthly_rate_or_else_weeks_or_days_of_a_shorter_one() {
        let shown = [
            Rates::new(
                Some(Aed::new(100)),
                Some(Aed::new(700)),
                Some(Aed::new(2000)),
            ),
            Rates::new(Some(Aed::new(100)), Some(Aed::new(700)), None),
            Rates::new(Some(Aed::new(100)), None, None),
            Rates::default(),
        ];

        let months = shown.map(Rates::month);
        let described = shown.map(Rates::describe);

        assert_eq!(
            months,
            [
                Some(Aed::new(2000)),
                Some(Aed::new(2800)),
                Some(Aed::new(3000)),
                None
            ]
        );
        assert_eq!(
            described,
            [
                "100 AED a day · 700 AED a week · 2,000 AED a month",
                "100 AED a day · 700 AED a week",
                "100 AED a day",
                "",
            ]
        );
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
