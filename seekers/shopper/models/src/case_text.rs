use serde::Deserialize;
use shopper_actions::models::{Case, Thing};
use shopper_domain::candidate::CandidateNumber;
use shopper_domain::goal::Weight;
use shopper_domain::picks::PassedOver;
use shopper_domain::report::{Claim, Report};

// a case as its models read it, in words, each thing numbered by its place among those given
pub struct CaseText<'a> {
    case: &'a Case<'a>,
    things: &'a [Thing<'a>],
}

impl<'a> CaseText<'a> {
    pub fn new(case: &'a Case<'a>) -> Self {
        Self {
            case,
            things: case.things(),
        }
    }

    // the same case with a share of its things in each, so many at most and as even as they can be
    pub fn portions(case: &'a Case<'a>, most: usize) -> Vec<Self> {
        let things = case.things();
        let portions = things.len().div_ceil(most).max(1);
        let size = things.len().div_ceil(portions).max(1);

        things.chunks(size).map(|things| Self { case, things }).collect()
    }

    // what the person is after, which stays the same from the sift to the comparison
    pub fn goal(&self) -> String {
        let goal = self.case.goal();

        let wants = goal.wants().iter().map(|want| {
            let number = want.number().value();
            format!("{number}. {}: {}", want.name(), want.terms().json())
        });
        let wants = wants.collect::<Vec<_>>().join("\n");

        let checks = (1..).zip(goal.checks()).map(|(number, check)| {
            let weight = match check.weight() {
                Weight::Safety => "safety",
                Weight::Must => "must",
                Weight::Nice => "nice to have",
            };
            format!("{number}. ({weight}) {}", check.what())
        });
        let checks = match checks.collect::<Vec<_>>().as_slice() {
            [] => "Nothing in particular is to be checked.".to_owned(),
            checks => format!("What to check of each thing:\n{}", checks.join("\n")),
        };

        let notes = match goal.notes() {
            "" => "Nothing is known of their taste.".to_owned(),
            notes => format!("Their taste: {notes}"),
        };

        let turned_down = self.case.turned_down().iter();
        let turned_down = turned_down.map(|candidate| format!("- {}", candidate.find().title()));
        let turned_down = match turned_down.collect::<Vec<_>>().as_slice() {
            [] => "They have turned nothing down.".to_owned(),
            titles => format!("They pressed ❌ on:\n{}", titles.join("\n")),
        };

        format!(
            "They are after: {}\n\nAny of these would do:\n{wants}\n\n{checks}\n\n{notes}\n\n{turned_down}",
            goal.title()
        )
    }

    // what is said of such things, each claim by its number among all of them
    pub fn reports(&self) -> Option<String> {
        if self.case.reports().is_empty() {
            return None;
        }

        let mut number = 0;
        let mut lines =
            vec!["What is said of such things by others than their sellers:".to_owned()];
        for report in self.case.reports() {
            lines.push(format!("\nOf {}:", report.about()));

            for answered in report.answers() {
                lines.push(format!("- {}", answered.question()));
                if answered.claims().is_empty() {
                    lines.push("  Nothing was found on it.".to_owned());
                }

                for claim in answered.claims() {
                    number += 1;
                    let when = claim.when().map(|when| format!(", {when}")).unwrap_or_default();
                    lines.push(format!(
                        "  [{number}] {} ({}{when})",
                        claim.says(),
                        claim.who()
                    ));
                }
            }
        }

        Some(lines.join("\n"))
    }

    // what such things are offered for: each market as its finder wrote it, with the wants it prices
    pub fn markets(&self) -> Option<String> {
        if self.case.markets().is_empty() {
            return None;
        }

        let markets = self.case.markets().iter().map(|market| {
            let wants = market.wants().iter().map(|want| want.name()).collect::<Vec<_>>();
            format!(
                "The market of {}:\n{}",
                wants.join(", "),
                market.text().text()
            )
        });

        Some(format!(
            "What such things are offered for, as finders told it, a line per listing, cheapest first:\n\n{}",
            markets.collect::<Vec<_>>().join("\n\n")
        ))
    }

    // the claim a model calls by this number, if it was given one
    pub fn claim(&self, number: usize) -> Option<&'a Claim> {
        let mut claims = self.case.reports().iter().copied().flat_map(Report::claims);

        claims.nth(number.checked_sub(1)?)
    }

    // each thing with its text as far as it fits; several wants are told apart, and so is what a watch found since
    pub fn things(&self, longest: usize) -> String {
        let has_several_wants = self.case.goal().wants().len() > 1;

        let things = (1..).zip(self.things).map(|(place, thing)| {
            let title = thing.candidate().find().title();
            let text = thing.text().chars().take(longest).collect::<String>();

            let wants = thing.wants().iter().map(|want| want.name()).collect::<Vec<_>>();
            let found_for = match has_several_wants {
                true => format!("\nfound for: {}", wants.join(", ")),
                false => String::new(),
            };
            let is_new = match self.case.news().contains(&thing.candidate().number()) {
                true => "\nnew: found after they were given the others",
                false => "",
            };

            format!("#{place} {title}{found_for}{is_new}\n{text}")
        });
        let things = things.collect::<Vec<_>>().join("\n\n");

        // many texts in another language draw a model into it, unless the last word is of the person's own
        format!(
            "{} things:\n\n{things}\n\nThat was all of them. Write in the language of \"{}\" and of what to check, \
             whatever language the texts are in.",
            self.things.len(),
            self.case.goal().title()
        )
    }

    // the thing a model calls by this number, if it was given one
    pub fn candidate(&self, place: usize) -> Option<CandidateNumber> {
        let thing = self.things.get(place.checked_sub(1)?)?;

        Some(thing.candidate().number())
    }

    pub fn passed_over(&self, left_out: &[LeftOutIn]) -> Vec<PassedOver> {
        let passed_over = left_out.iter().map(|left_out| {
            let candidates = left_out.numbers.iter().filter_map(|place| self.candidate(*place));
            PassedOver::new(left_out.why.trim(), candidates.collect())
        });

        passed_over.filter(|passed_over| !passed_over.candidates().is_empty()).collect()
    }
}

// things left out for one reason, as a model answers it
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeftOutIn {
    why: String,
    numbers: Vec<usize>,
}
