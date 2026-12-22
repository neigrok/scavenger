use std::cmp::Reverse;

use crate::listing::ListingNumber;
use crate::needs::{Judged, Need, Score};
use crate::report::Claim;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListingPick {
    listing: ListingNumber,
    name: String,
    price: Option<String>,
    market: Option<String>,
    speaks_for: String,
    speaks_against: Option<String>,
    judged: Vec<Judged>,
}

impl ListingPick {
    pub fn new(
        listing: ListingNumber,
        name: &str,
        price: Option<&str>,
        market: Option<&str>,
        speaks_for: &str,
        speaks_against: Option<&str>,
        judged: Vec<Judged>,
    ) -> Self {
        Self {
            listing,
            name: name.to_owned(),
            price: price.map(str::to_owned),
            market: market.map(str::to_owned),
            speaks_for: speaks_for.to_owned(),
            speaks_against: speaks_against.map(str::to_owned),
            judged,
        }
    }

    pub fn listing(&self) -> ListingNumber {
        self.listing
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn price(&self) -> Option<&str> {
        self.price.as_deref()
    }
    pub fn market(&self) -> Option<&str> {
        self.market.as_deref()
    }
    pub fn speaks_for(&self) -> &str {
        &self.speaks_for
    }
    pub fn speaks_against(&self) -> Option<&str> {
        self.speaks_against.as_deref()
    }
    pub fn judged(&self) -> &[Judged] {
        &self.judged
    }
    pub fn score(&self) -> Option<Score> {
        Score::new(&self.judged)
    }
    pub fn failed_safety(&self) -> Option<&Judged> {
        self.judged.iter().find(|judged| judged.fails_safety())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListingPassedOver {
    why: String,
    listings: Vec<ListingNumber>,
}

impl ListingPassedOver {
    pub fn new(why: &str, listings: Vec<ListingNumber>) -> Self {
        Self {
            why: why.to_owned(),
            listings,
        }
    }
    pub fn why(&self) -> &str {
        &self.why
    }
    pub fn listings(&self) -> &[ListingNumber] {
        &self.listings
    }
}

// what a buyer of such things has to know before paying, and whose word it rests on
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    text: String,
    source: Claim,
}

impl Warning {
    pub fn new(text: &str, source: Claim) -> Self {
        Self {
            text: text.to_owned(),
            source,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn source(&self) -> &Claim {
        &self.source
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListingPicks {
    advice: String,
    warnings: Vec<Warning>,
    picks: Vec<ListingPick>,
    passed_over: Vec<ListingPassedOver>,
}

impl ListingPicks {
    pub const MOST: usize = 5;

    pub fn new(
        advice: &str,
        warnings: Vec<Warning>,
        picks: Vec<ListingPick>,
        passed_over: Vec<ListingPassedOver>,
    ) -> Self {
        let (unsafe_picks, mut picks): (Vec<_>, Vec<_>) =
            picks.into_iter().partition(|pick| pick.failed_safety().is_some());
        picks.sort_by_key(|pick| Reverse(pick.score()));
        let unsafe_passed = unsafe_picks.iter().filter_map(|pick| {
            let failed = pick.failed_safety()?;
            let why = match failed.why() {
                "" => failed.need().what().to_owned(),
                why => format!("{}: {why}", failed.need().what()),
            };
            Some(ListingPassedOver::new(&why, vec![pick.listing()]))
        });
        Self {
            advice: advice.to_owned(),
            warnings,
            picks: picks.into_iter().take(Self::MOST).collect(),
            passed_over: unsafe_passed.chain(passed_over).collect(),
        }
    }

    pub fn advice(&self) -> &str {
        &self.advice
    }
    pub fn warnings(&self) -> &[Warning] {
        &self.warnings
    }
    pub fn picks(&self) -> &[ListingPick] {
        &self.picks
    }
    pub fn passed_over(&self) -> &[ListingPassedOver] {
        &self.passed_over
    }
}

#[derive(Clone, Debug)]
pub struct PickDraft {
    pub listing: ListingNumber,
    pub name: String,
    pub price: Option<String>,
    pub market: Option<String>,
    pub speaks_for: String,
    pub speaks_against: Option<String>,
    pub judged: Vec<JudgedDraft>,
}

#[derive(Clone, Debug)]
pub struct JudgedDraft {
    pub need: String,
    pub meets: crate::needs::Meets,
    pub why: String,
    pub source_url: Option<String>,
}

#[derive(Clone, Debug)]
pub struct WarningDraft {
    pub text: String,
    pub source_url: String,
}

#[derive(Clone, Debug)]
pub struct PicksProposal {
    pub needs: Vec<Need>,
    pub advice: String,
    pub picks: Vec<PickDraft>,
    pub warnings: Vec<WarningDraft>,
    pub passed_over: Vec<(String, Vec<ListingNumber>)>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::needs::{Meets, Weight};

    #[test]
    fn a_thing_that_fails_a_need_of_safety_is_never_advised_and_the_rest_go_best_first_by_their_score()
     {
        let rear_seats = Need::new(
            "Safe for a baby in the back",
            Weight::Safety,
            "a baby rides in the back",
        );
        let cheap = Need::new("Cheap to own", Weight::Must, "you said so");
        let pick = |number, name: &str, judged| {
            let listing = ListingNumber::new(number);
            ListingPick::new(listing, name, None, None, "Cheap", None, judged)
        };

        let small_car = pick(
            1,
            "Small car",
            vec![
                Judged::new(&rear_seats, Meets::No, "front airbags only"),
                Judged::new(&cheap, Meets::Yes, "2,000 AED a year"),
            ],
        );
        let older_car = pick(
            2,
            "Older car",
            vec![
                Judged::new(&rear_seats, Meets::Unknown, ""),
                Judged::new(&cheap, Meets::Yes, "2,200 AED a year"),
            ],
        );
        let family_car = pick(
            3,
            "Family car",
            vec![
                Judged::new(&rear_seats, Meets::Yes, "seven airbags"),
                Judged::new(&cheap, Meets::Partly, "3,000 AED a year"),
            ],
        );
        let too_old = ListingPassedOver::new("Too old", vec![ListingNumber::new(4)]);

        let picks = ListingPicks::new(
            "Take the family car.",
            Vec::new(),
            vec![small_car, older_car, family_car],
            vec![too_old],
        );

        let picked = picks.picks().iter().map(|pick| (pick.name(), pick.score().map(Score::value)));
        let passed_over =
            picks.passed_over().iter().map(|passed| (passed.why(), passed.listings()));
        assert_eq!(
            picked.collect::<Vec<_>>(),
            [("Family car", Some(80)), ("Older car", Some(55))]
        );
        assert_eq!(
            passed_over.collect::<Vec<_>>(),
            [
                (
                    "Safe for a baby in the back: front airbags only",
                    &[ListingNumber::new(1)][..]
                ),
                ("Too old", &[ListingNumber::new(4)][..]),
            ]
        );
    }
}
