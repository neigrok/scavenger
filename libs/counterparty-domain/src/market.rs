use std::collections::BTreeMap;
use std::fmt;

use time::OffsetDateTime;
use time::macros::format_description;

// the cheapest listings all have their lines, and a counterparty reads their own pages first: the low end is where the
// reasons differ most (docs/market-orders.md §3.1)
pub const CHEAPEST: usize = 100;

// a market has this many lines at most
pub const LINES: usize = 300;

// a line describes its listing in about this many characters
const DESCRIBED: usize = 200;

// what a listing is offered for: an amount in hundredths of its currency, and for a rent the time it is for
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Price {
    hundredths: u64,
    currency: String,
    per: Option<String>,
}

impl Price {
    pub fn new(hundredths: u64, currency: &str) -> Self {
        Self {
            hundredths,
            currency: currency.to_uppercase(),
            per: None,
        }
    }

    pub fn whole(units: u64, currency: &str) -> Self {
        Self::new(units.saturating_mul(100), currency)
    }

    // a rent: "month", "year"
    pub fn per(self, period: &str) -> Self {
        Self {
            per: Some(period.to_owned()),
            ..self
        }
    }

    pub fn hundredths(&self) -> u64 {
        self.hundredths
    }

    pub fn currency(&self) -> &str {
        &self.currency
    }

    pub fn period(&self) -> Option<&str> {
        self.per.as_deref()
    }

    // as an order's budget states it: 27500.00
    pub fn amount(&self) -> String {
        format!("{}.{:02}", self.hundredths / 100, self.hundredths % 100)
    }
}

// AED 27,500, AED 12.50, AED 95,000 a year
impl fmt::Display for Price {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let whole = grouped(self.hundredths / 100);

        match self.hundredths % 100 {
            0 => write!(f, "{} {whole}", self.currency)?,
            fraction => write!(f, "{} {whole}.{fraction:02}", self.currency)?,
        }

        match &self.per {
            Some(period) => write!(f, " a {period}"),
            None => Ok(()),
        }
    }
}

// one listing of a market: its price, its line's words, and all the counterparty has of it in words
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    price: Price,
    line: String,
    description: String,
    url: Option<String>,
    opened: bool,
}

impl Offer {
    // the line is its parts in their order, the title first and what the seller wrote last, on one line and cut at
    // about 200 characters
    pub fn new(price: Price, parts: &[&str], description: &str) -> Self {
        let line = parts
            .iter()
            .map(|part| part.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");

        let line = match line.char_indices().nth(DESCRIBED) {
            Some((cut, _)) => {
                let kept = line[..cut].rsplit_once(' ').map_or(&line[..cut], |(words, _)| words);

                format!("{}…", kept.trim_end_matches([' ', '·']))
            }
            None => line,
        };

        Self {
            price,
            line,
            description: description.trim().to_owned(),
            url: None,
            opened: false,
        }
    }

    pub fn with_url(self, url: &str) -> Self {
        Self {
            url: Some(url.to_owned()),
            ..self
        }
    }

    // its own page was read, so its line has what the seller wrote
    pub fn opened(self) -> Self {
        Self {
            opened: true,
            ..self
        }
    }

    pub fn price(&self) -> &Price {
        &self.price
    }

    pub fn line(&self) -> &str {
        &self.line
    }

    pub fn description(&self) -> &str {
        &self.description
    }

    pub fn url(&self) -> Option<&str> {
        self.url.as_deref()
    }

    pub fn is_opened(&self) -> bool {
        self.opened
    }
}

// what the things in a segment are offered for, as one counterparty tells it: what it read, in the place's own words, and
// nothing judged (docs/market-orders.md)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Market {
    segment: String,
    place: String,
    looked_at: OffsetDateTime,
    url: Option<String>,
    since: Option<OffsetDateTime>,
    listed: Option<usize>,
    unpriced: usize,
    offers: Vec<Offer>,
    not_checked: Vec<String>,
}

impl Market {
    // the offers priced as most are, cheapest first. One in another currency or for another time is no price to set
    // beside theirs, and is counted with those that have none
    pub fn new(
        segment: &str,
        place: &str,
        looked_at: OffsetDateTime,
        offers: Vec<Offer>,
        unpriced: usize,
    ) -> Self {
        let mut usual = BTreeMap::<(&str, Option<&str>), usize>::new();

        for offer in &offers {
            *usual.entry((offer.price.currency(), offer.price.period())).or_default() += 1;
        }

        let usual = usual
            .into_iter()
            .max_by_key(|(_, count)| *count)
            .map(|((currency, period), _)| (currency.to_owned(), period.map(str::to_owned)));

        let (mut priced, otherwise): (Vec<_>, Vec<_>) = offers.into_iter().partition(|offer| {
            usual.as_ref().is_some_and(|(currency, period)| {
                offer.price.currency() == currency && offer.price.period() == period.as_deref()
            })
        });

        priced.sort_by_key(|offer| offer.price.hundredths());

        Self {
            segment: segment.to_owned(),
            place: place.to_owned(),
            looked_at,
            url: None,
            since: None,
            listed: None,
            unpriced: unpriced + otherwise.len(),
            offers: priced,
            not_checked: Vec::new(),
        }
    }

    pub fn with_url(self, url: &str) -> Self {
        Self {
            url: Some(url.to_owned()),
            ..self
        }
    }

    // how far back its listings go, where offers never end, as a chat's posts
    pub fn with_since(self, since: OffsetDateTime) -> Self {
        Self {
            since: Some(since),
            ..self
        }
    }

    // how many the place lists, when that is more than were read
    pub fn with_listed(self, listed: usize) -> Self {
        Self {
            listed: Some(listed),
            ..self
        }
    }

    // what the segment asks that the counterparty couldn't check, in its own words: "the year, which some listings don't say"
    pub fn with_not_checked(self, not_checked: Vec<String>) -> Self {
        Self {
            not_checked,
            ..self
        }
    }

    pub fn looked_at(&self) -> OffsetDateTime {
        self.looked_at
    }

    pub fn url(&self) -> Option<&str> {
        self.url.as_deref()
    }

    pub fn read(&self) -> usize {
        self.offers.len() + self.unpriced
    }

    // Market: "tesla model 3" in Motors, in Dubai, 412 listings
    pub fn title(&self) -> String {
        match self.read() {
            1 => format!("Market: {}, 1 listing", self.segment),
            read => format!(
                "Market: {}, {} listings",
                self.segment,
                grouped(read as u64)
            ),
        }
    }

    // each offer that has a line, numbered from 1, cheapest first: every one while they are few, else the cheapest and
    // the rest spread evenly over the others in the order of their prices, the dearest among them
    pub fn lines(&self) -> Vec<(usize, &Offer)> {
        let (cheapest, others) = self.offers.split_at(self.offers.len().min(CHEAPEST));
        let spread = LINES - CHEAPEST;

        let others = match others.len() <= spread {
            true => others.iter().collect::<Vec<_>>(),
            false => (0..spread)
                .map(|index| &others[index * (others.len() - 1) / (spread - 1)])
                .collect(),
        };

        cheapest.iter().chain(others).enumerate().map(|(index, offer)| (index + 1, offer)).collect()
    }

    // market.txt: a header in the counterparty's words, then a line for each listing, cheapest first, after an empty line
    pub fn text(&self) -> String {
        let lines = self.lines();

        let at = self
            .looked_at
            .format(format_description!("[year]-[month]-[day] [hour]:[minute]"))
            .unwrap_or_default();
        let placed = format!("{}, on {} at {at} UTC.", self.segment, self.place);

        if self.read() == 0 {
            return format!("{placed}\nNo listings.\n");
        }

        let mut said = match self.read() {
            1 => "1 listing".to_owned(),
            read => format!("{} listings", grouped(read as u64)),
        };

        if let Some(since) = self.since {
            said.push_str(&format!(" posted since {}", since.date()));
        }

        if let Some(listed) = self.listed {
            said.push_str(&format!(
                ", the newest of the {} it lists",
                grouped(listed as u64)
            ));
        }

        match self.unpriced {
            0 => said.push('.'),
            unpriced => said.push_str(&format!(
                ", {} of them without a price.",
                grouped(unpriced as u64)
            )),
        }

        let others = self.offers.len().saturating_sub(CHEAPEST);
        let left_out = self.offers.len() - lines.len();

        if left_out > 0 {
            said.push_str(&format!(
                " Below are the {CHEAPEST} cheapest and {} spread evenly over the other {}; {} are left out.",
                LINES - CHEAPEST,
                grouped(others as u64),
                grouped(left_out as u64)
            ));
        }

        let opened = lines.iter().filter(|(_, offer)| offer.is_opened()).count();
        let cheapest_opened = lines.iter().take_while(|(_, offer)| offer.is_opened()).count();

        match (opened, opened == lines.len(), opened == cheapest_opened) {
            (_, true, _) => {}
            (0, false, _) => said.push_str(" None was opened: a line shows no more than the search lists."),
            (1, false, true) => {
                said.push_str(" Only the cheapest was opened; the others show no more than the search lists.")
            }
            (opened, false, true) => said.push_str(&format!(
                " Only the {opened} cheapest were opened; the others show no more than the search lists."
            )),
            (opened, false, false) => said.push_str(&format!(
                " {opened} of them were opened; the others show no more than the search lists."
            )),
        }

        let mut header = vec![placed, said];

        if !self.not_checked.is_empty() {
            header.push(format!("Not checked: {}.", self.not_checked.join("; ")));
        }

        let listed = lines
            .iter()
            .map(|(number, offer)| format!("{} · {number} · {}\n", offer.price, offer.line))
            .collect::<String>();

        match listed.is_empty() {
            true => format!("{}\n", header.join("\n")),
            false => format!("{}\n\n{listed}", header.join("\n")),
        }
    }
}

// 27500 as 27,500
fn grouped(number: u64) -> String {
    let digits = number.to_string();

    digits
        .as_bytes()
        .rchunks(3)
        .rev()
        .map(|group| String::from_utf8_lossy(group).into_owned())
        .collect::<Vec<_>>()
        .join(",")
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    fn tesla(price: u64, words: &str) -> Offer {
        Offer::new(Price::whole(price, "AED"), &["Tesla Model 3", words], "")
    }

    #[test]
    fn a_few_listings_each_have_a_line_cheapest_first_and_say_which_were_opened() {
        let offers = vec![
            tesla(96000, "2022 · 48,000 km").with_url("https://example.com/ad/3"),
            tesla(21000, "2019 · Battery dead, sold as is").opened(),
            Offer::new(
                Price::whole(1200, "AED").per("month"),
                &["Tesla Model 3 to rent"],
                "",
            ),
            tesla(
                27500,
                "2019 ·\n No battery.   Doors and glass are original.",
            )
            .opened(),
        ];

        let market = Market::new(
            "\"tesla model 3\" in Motors, in Dubai",
            "Dubizzle",
            datetime!(2026-12-16 06:04:31 UTC),
            offers,
            1,
        )
        .with_not_checked(vec!["the year, which some listings don't say".to_owned()]);

        assert_eq!(
            market.title(),
            "Market: \"tesla model 3\" in Motors, in Dubai, 5 listings"
        );
        assert_eq!(
            market.text(),
            "\"tesla model 3\" in Motors, in Dubai, on Dubizzle at 2026-12-16 06:04 UTC.\n\
             5 listings, 2 of them without a price. Only the 2 cheapest were opened; the others show no more than \
             the search lists.\n\
             Not checked: the year, which some listings don't say.\n\
             \n\
             AED 21,000 · 1 · Tesla Model 3 · 2019 · Battery dead, sold as is\n\
             AED 27,500 · 2 · Tesla Model 3 · 2019 · No battery. Doors and glass are original.\n\
             AED 96,000 · 3 · Tesla Model 3 · 2022 · 48,000 km\n"
        );
    }

    #[test]
    fn many_listings_have_lines_for_the_cheapest_and_for_the_rest_spread_up_to_the_dearest() {
        let offers = (1..=1000).rev().map(|price| tesla(price * 100, "")).collect::<Vec<_>>();

        let market = Market::new(
            "\"tesla\" in Motors",
            "Dubizzle",
            datetime!(2026-12-16 06:04 UTC),
            offers,
            0,
        )
        .with_listed(2500);

        let lines = market.lines();
        let prices =
            lines.iter().map(|(_, offer)| offer.price().hundredths() / 100).collect::<Vec<_>>();
        let header = market.text().lines().nth(1).map(str::to_owned);

        assert_eq!(lines.len(), 300);
        assert_eq!(lines.last().map(|(number, _)| *number), Some(300));
        assert_eq!(prices[..3], [100, 200, 300]);
        assert_eq!(prices[99..102], [10000, 10100, 10500]);
        assert_eq!(prices.last(), Some(&100000));
        assert_eq!(
            header.as_deref(),
            Some(
                "1,000 listings, the newest of the 2,500 it lists. Below are the 100 cheapest and 200 spread evenly \
                 over the other 900; 700 are left out. None was opened: a line shows no more than the search lists."
            )
        );
    }

    #[test]
    fn a_line_is_cut_at_about_two_hundred_characters_and_a_price_written_as_people_read_it() {
        let long = Offer::new(
            Price::new(1250, "aed"),
            &["Sofa", &"very soft ".repeat(30)],
            "",
        );
        let rent = Price::whole(95000, "AED").per("year");

        assert_eq!(long.line().chars().count(), 197);
        assert!(long.line().ends_with("soft…"));
        assert_eq!(
            [
                long.price().to_string(),
                long.price().amount(),
                rent.to_string()
            ],
            ["AED 12.50", "12.50", "AED 95,000 a year"]
        );
    }

    #[test]
    fn a_market_of_nothing_says_so() {
        let market = Market::new(
            "\"tesla\" in Motors",
            "Dubizzle",
            datetime!(2026-12-16 06:04 UTC),
            Vec::new(),
            0,
        );

        assert_eq!(
            market.text(),
            "\"tesla\" in Motors, on Dubizzle at 2026-12-16 06:04 UTC.\nNo listings.\n"
        );
    }
}
