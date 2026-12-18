use time::{Duration, OffsetDateTime};
use uuid::{Uuid, uuid};

use crate::candidate::FindingPlace;
use crate::search::CounterpartyId;

// the namespace segments are named in
const SEGMENTS: Uuid = uuid!("3b0f6f8e-58a4-4d5c-a0c2-7d2e6f1b9a47");

// all the things like a want's, as a market order's content without its answer (docs/market-orders.md §1): wider than
// the want's terms, and with no price. The agent writes it and counterparties read it; the same text is the same segment,
// whoever it was written for
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment(String);

impl Segment {
    pub fn new(json: &str) -> Self {
        Self(json.to_owned())
    }

    pub fn json(&self) -> &str {
        &self.0
    }

    pub fn id(&self) -> SegmentId {
        SegmentId(Uuid::new_v5(&SEGMENTS, self.0.as_bytes()))
    }
}

// a segment with how people call its things, "Toyota Yaris", for a market read by itself, with no want to name it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedSegment {
    name: String,
    segment: Segment,
}

impl NamedSegment {
    pub fn new(name: &str, segment: Segment) -> Self {
        Self {
            name: name.to_owned(),
            segment,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn segment(&self) -> &Segment {
        &self.segment
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SegmentId(Uuid);

impl SegmentId {
    pub fn new(id: Uuid) -> Self {
        Self(id)
    }

    pub fn uuid(self) -> Uuid {
        self.0
    }
}

// what the things of a segment are offered for, as one counterparty told it last: where its finding is at the broker, which
// keeps its files
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Market {
    segment: SegmentId,
    counterparty: CounterpartyId,
    // as its finding is called: "Market: Nissan Patrol in Dubai, 605 listings"
    title: String,
    place: FindingPlace,
    told_at: OffsetDateTime,
}

impl Market {
    // how long a market is read as it was told before it is asked for again
    pub const FRESH: Duration = Duration::weeks(1);

    pub fn new(
        segment: SegmentId,
        counterparty: CounterpartyId,
        title: &str,
        place: FindingPlace,
        told_at: OffsetDateTime,
    ) -> Self {
        Self {
            segment,
            counterparty,
            title: title.to_owned(),
            place,
            told_at,
        }
    }

    pub fn is_fresh(&self, now: OffsetDateTime) -> bool {
        now < self.told_at + Self::FRESH
    }

    pub fn segment(&self) -> SegmentId {
        self.segment
    }

    pub fn counterparty(&self) -> &CounterpartyId {
        &self.counterparty
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn place(&self) -> FindingPlace {
        self.place
    }

    pub fn told_at(&self) -> OffsetDateTime {
        self.told_at
    }
}

// a market as its counterparty wrote it (docs/market-orders.md §3.1): a header, an empty line, then a line for each listing,
// cheapest first, as "AED 21,000 · 1 · Tesla Model 3 · 2019 · Battery dead"
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarketText {
    header: String,
    lines: Vec<String>,
}

impl MarketText {
    pub fn new(text: &str) -> Self {
        let (header, lines) = text.split_once("\n\n").unwrap_or((text, ""));
        let lines = lines.lines().map(str::trim).filter(|line| !line.is_empty());

        Self {
            header: header.trim().to_owned(),
            lines: lines.map(str::to_owned).collect(),
        }
    }

    // the lines priced from one amount to another, in whole units of their currency; with neither, every line
    pub fn lines_within(&self, from: Option<u64>, to: Option<u64>) -> Vec<&str> {
        if from.is_none() && to.is_none() {
            return self.lines.iter().map(String::as_str).collect();
        }

        let amount = |line: &str| {
            let price = line.split(" · ").next()?;
            let figure = price.split_whitespace().nth(1)?;
            let whole = figure.split('.').next()?.replace(',', "");

            whole.parse::<u64>().ok()
        };
        let is_within = |line: &&String| {
            amount(line).is_some_and(|amount| {
                from.is_none_or(|from| amount >= from) && to.is_none_or(|to| amount <= to)
            })
        };

        self.lines.iter().filter(is_within).map(String::as_str).collect()
    }

    // the whole of it, as a model reads it
    pub fn text(&self) -> String {
        format!("{}\n\n{}", self.header, self.lines.join("\n"))
    }

    pub fn header(&self) -> &str {
        &self.header
    }

    pub fn lines(&self) -> &[String] {
        &self.lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_markets_lines_are_read_within_a_price_range_and_its_header_apart() {
        let market = MarketText::new(
            "Grey sofa, in Dubai, on Big Shop at 2026-12-16 06:00 UTC.\n4 listings, 1 of them without a price.\n\n\
             AED 900 · 1 · Grey sofa · torn\n\
             AED 1,500.50 · 2 · Grey sofa · as new\n\
             AED 2,000 a year · 3 · Grey sofa for rent\n\
             AED 9,000 · 4 · Grey sofa · Italian, 2024\n",
        );

        assert_eq!(
            market.header(),
            "Grey sofa, in Dubai, on Big Shop at 2026-12-16 06:00 UTC.\n4 listings, 1 of them without a price."
        );
        assert_eq!(
            market.lines_within(Some(1_000), Some(2_000)),
            [
                "AED 1,500.50 · 2 · Grey sofa · as new",
                "AED 2,000 a year · 3 · Grey sofa for rent",
            ]
        );
        assert_eq!(
            market.lines_within(None, Some(900)),
            ["AED 900 · 1 · Grey sofa · torn"]
        );
        assert_eq!(market.lines_within(None, None).len(), 4);
    }
}
