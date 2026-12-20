use std::cmp::Reverse;

use crate::candidate::CandidateNumber;
use crate::needs::{Judged, Score};
use crate::report::Claim;

// how well a thing suits its person as far as a glance tells, from 0, something else altogether, to 10
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Fit(u8);

impl Fit {
    // under this, a thing isn't what they are after, or fails what they can't do without
    const WOULD_DO: Self = Self(4);

    pub fn new(fit: u8) -> Self {
        Self(fit)
    }

    pub fn would_do(self) -> bool {
        self >= Self::WOULD_DO
    }
}

// what was thought of a candidate at a glance
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Glance {
    candidate: CandidateNumber,
    fit: Fit,
    why: String,
}

impl Glance {
    pub fn new(candidate: CandidateNumber, fit: Fit, why: &str) -> Self {
        Self {
            candidate,
            fit,
            why: why.to_owned(),
        }
    }

    pub fn candidate(&self) -> CandidateNumber {
        self.candidate
    }

    pub fn fit(&self) -> Fit {
        self.fit
    }

    pub fn why(&self) -> &str {
        &self.why
    }
}

// why some of the candidates weren't chosen, for all it was the reason for
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PassedOver {
    why: String,
    candidates: Vec<CandidateNumber>,
}

impl PassedOver {
    pub fn new(why: &str, candidates: Vec<CandidateNumber>) -> Self {
        Self {
            why: why.to_owned(),
            candidates,
        }
    }

    pub fn why(&self) -> &str {
        &self.why
    }

    pub fn candidates(&self) -> &[CandidateNumber] {
        &self.candidates
    }
}

// the candidates worth a close look, out of all that was found
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortlist {
    kept: Vec<CandidateNumber>,
    passed_over: Vec<PassedOver>,
}

impl Shortlist {
    // the most that are compared closely
    pub const MOST: usize = 10;

    pub fn new(kept: Vec<CandidateNumber>, passed_over: Vec<PassedOver>) -> Self {
        Self {
            kept: kept.into_iter().take(Self::MOST).collect(),
            passed_over,
        }
    }

    pub fn kept(&self) -> &[CandidateNumber] {
        &self.kept
    }

    pub fn passed_over(&self) -> &[PassedOver] {
        &self.passed_over
    }
}

// a candidate advised, with what speaks for and against it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    candidate: CandidateNumber,
    name: String,
    price: Option<String>,
    // how its price stands against like things in the market: "about 8,000 AED under like ones"
    market: Option<String>,
    speaks_for: String,
    speaks_against: Option<String>,
    // how it stands on each of its person's needs
    judged: Vec<Judged>,
}

impl Pick {
    pub fn new(candidate: CandidateNumber, name: &str, speaks_for: &str) -> Self {
        Self {
            candidate,
            name: name.to_owned(),
            price: None,
            market: None,
            speaks_for: speaks_for.to_owned(),
            speaks_against: None,
            judged: Vec::new(),
        }
    }

    pub fn with_price(self, price: Option<&str>) -> Self {
        Self {
            price: price.map(str::to_owned),
            ..self
        }
    }

    pub fn with_market(self, market: Option<&str>) -> Self {
        Self {
            market: market.map(str::to_owned),
            ..self
        }
    }

    pub fn with_speaks_against(self, speaks_against: Option<&str>) -> Self {
        Self {
            speaks_against: speaks_against.map(str::to_owned),
            ..self
        }
    }

    pub fn with_judged(self, judged: Vec<Judged>) -> Self {
        Self { judged, ..self }
    }

    pub fn candidate(&self) -> CandidateNumber {
        self.candidate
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

    // the first need that could hurt someone and doesn't hold for it, if any
    pub fn failed_safety(&self) -> Option<&Judged> {
        self.judged.iter().find(|judged| judged.fails_safety())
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

// the few candidates advised, best first, and why the rest weren't; none at all when nothing found would do
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picks {
    advice: String,
    warnings: Vec<Warning>,
    picks: Vec<Pick>,
    passed_over: Vec<PassedOver>,
}

impl Picks {
    // people choose well between a few, and badly among many
    pub const MOST: usize = 5;
    // more of them, and none is read
    const MOST_WARNINGS: usize = 3;

    // best first by how well each meets the needs. A thing that fails a need of safety is never advised, whatever was
    // said for it: it is the nearest miss, with that need as why
    pub fn new(advice: &str, picks: Vec<Pick>, passed_over: Vec<PassedOver>) -> Self {
        let (unsafe_picks, mut picks): (Vec<Pick>, Vec<Pick>) =
            picks.into_iter().partition(|pick| pick.failed_safety().is_some());
        picks.sort_by_key(|pick| Reverse(pick.score()));

        let unsafe_picks = unsafe_picks.iter().filter_map(|pick| {
            let failed = pick.failed_safety()?;
            let why = match failed.why() {
                "" => failed.need().what().to_owned(),
                why => format!("{}: {why}", failed.need().what()),
            };

            Some(PassedOver::new(&why, vec![pick.candidate()]))
        });

        Self {
            advice: advice.to_owned(),
            warnings: Vec::new(),
            picks: picks.into_iter().take(Self::MOST).collect(),
            passed_over: unsafe_picks.chain(passed_over).collect(),
        }
    }

    pub fn with_warnings(self, warnings: Vec<Warning>) -> Self {
        Self {
            warnings: warnings.into_iter().take(Self::MOST_WARNINGS).collect(),
            ..self
        }
    }

    // what the sift had passed over comes after what the comparison did
    pub fn after(self, shortlist: &Shortlist) -> Self {
        let mut passed_over = self.passed_over;
        passed_over.extend(shortlist.passed_over.iter().cloned());

        Self {
            passed_over,
            ..self
        }
    }

    // after a round of a watch: what was passed over before stays so, unless it is picked now
    pub fn after_round(self, before: &Picks) -> Self {
        let picked = self.picks.iter().map(Pick::candidate).collect::<Vec<_>>();

        let mut passed_over = self.passed_over;
        for earlier in &before.passed_over {
            let candidates =
                earlier.candidates.iter().filter(|candidate| !picked.contains(candidate));
            let candidates = candidates.copied().collect::<Vec<_>>();

            if !candidates.is_empty() {
                passed_over.push(PassedOver::new(&earlier.why, candidates));
            }
        }

        Self {
            passed_over,
            ..self
        }
    }

    pub fn advice(&self) -> &str {
        &self.advice
    }

    pub fn warnings(&self) -> &[Warning] {
        &self.warnings
    }

    pub fn picks(&self) -> &[Pick] {
        &self.picks
    }

    pub fn passed_over(&self) -> &[PassedOver] {
        &self.passed_over
    }
}

// what an errand came to
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ending {
    Picked(Picks),
    // what they asked is answered by the reports it has
    Told,
    NothingFound,
    // its research came to no conclusion, so there was nothing to look for
    Unresearched,
    // a step it couldn't do without failed for good
    Failed,
}

impl Ending {
    pub fn picks(&self) -> Option<&Picks> {
        match self {
            Ending::Picked(picks) => Some(picks),
            Ending::Told | Ending::NothingFound | Ending::Unresearched | Ending::Failed => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::needs::{Meets, Need, Weight};

    #[test]
    fn a_thing_that_fails_a_need_of_safety_is_never_advised_and_the_rest_go_best_first_by_their_score()
     {
        let rear_seats = Need::new(
            "Safe for a baby in the back",
            Weight::Safety,
            "a baby rides in the back",
        );
        let cheap = Need::new("Cheap to own", Weight::Must, "you said so");

        let small_car = Pick::new(CandidateNumber::new(1), "Small car", "The cheapest")
            .with_judged(vec![
                Judged::new(&rear_seats, Meets::No, "front airbags only"),
                Judged::new(&cheap, Meets::Yes, "2,000 AED a year"),
            ]);
        let older_car = Pick::new(CandidateNumber::new(2), "Older car", "Cheap").with_judged(vec![
            Judged::new(&rear_seats, Meets::Unknown, ""),
            Judged::new(&cheap, Meets::Yes, "2,200 AED a year"),
        ]);
        let family_car = Pick::new(CandidateNumber::new(3), "Family car", "The safest")
            .with_judged(vec![
                Judged::new(&rear_seats, Meets::Yes, "seven airbags"),
                Judged::new(&cheap, Meets::Partly, "3,000 AED a year"),
            ]);
        let too_old = PassedOver::new("Too old", vec![CandidateNumber::new(4)]);

        let picks = Picks::new(
            "Take the small car.",
            vec![small_car, older_car, family_car],
            vec![too_old],
        );

        let picked = picks.picks().iter().map(|pick| (pick.name(), pick.score().map(Score::value)));
        let passed_over =
            picks.passed_over().iter().map(|passed| (passed.why(), passed.candidates()));
        assert_eq!(
            picked.collect::<Vec<_>>(),
            [("Family car", Some(80)), ("Older car", Some(55))]
        );
        assert_eq!(
            passed_over.collect::<Vec<_>>(),
            [
                (
                    "Safe for a baby in the back: front airbags only",
                    &[CandidateNumber::new(1)][..]
                ),
                ("Too old", &[CandidateNumber::new(4)][..]),
            ]
        );
    }
}
