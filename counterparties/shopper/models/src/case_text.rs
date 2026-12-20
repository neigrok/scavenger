use serde::Deserialize;
use shopper_actions::models::{Case, Thing};
use shopper_domain::candidate::CandidateNumber;
use shopper_domain::needs::{Judged, Weight};
use shopper_domain::picks::PassedOver;
use shopper_domain::report::{Claim, Report};
use shopper_domain::research::Research;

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

        let needs = (1..).zip(goal.needs()).map(|(number, need)| {
            let weight = match need.weight() {
                Weight::Safety => "safety",
                Weight::Must => "must",
                Weight::Nice => "nice to have",
            };
            match need.why() {
                "" => format!("{number}. ({weight}) {}", need.what()),
                why => format!("{number}. ({weight}) {}, as {why}", need.what()),
            }
        });
        let needs = match needs.collect::<Vec<_>>().as_slice() {
            [] => "Nothing in particular is known of what they need of it.".to_owned(),
            needs => format!("What they need of it, and why:\n{}", needs.join("\n")),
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
            "They are after: {}\n\nAny of these would do:\n{wants}\n\n{needs}\n\n{notes}\n\n{turned_down}",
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
                    lines.push(format!("  [{number}] {}", said(claim)));
                }
            }
        }

        Some(lines.join("\n"))
    }

    // what research found before anything was looked for, each claim numbered on from those of the reports
    pub fn research(&self) -> Option<String> {
        let research = self.case.research()?;
        let guide = research.guide().unwrap_or_default();
        if guide.is_empty() && research.assessments().is_empty() {
            return None;
        }

        let mut number = self.case.reports().iter().flat_map(|report| report.claims()).count();
        let mut lines =
            vec!["What research found of such things, before any was looked for:".to_owned()];
        for line in guide {
            lines.push(format!("- {}", line.says()));

            for claim in line.sources() {
                number += 1;
                lines.push(format!("  [{number}] {}", said(claim)));
            }
        }

        for assessment in research.assessments() {
            lines.push(format!("\nOf every {}, need by need:", assessment.name()));

            for judged in assessment.judged() {
                lines.push(format!("- {}: {}", judged.need().what(), verdict(judged)));

                if let Some(claim) = judged.source() {
                    number += 1;
                    lines.push(format!("  [{number}] {}", said(claim)));
                }
            }
        }

        Some(lines.join("\n"))
    }

    // what such things are offered for: each market as its counterparty wrote it, with the wants it prices
    pub fn markets(&self) -> Option<String> {
        if self.case.markets().is_empty() {
            return None;
        }

        let markets = self.case.markets().iter().map(|market| {
            format!(
                "The market of {}:\n{}",
                market.names().join(", "),
                market.text().text()
            )
        });

        Some(format!(
            "What such things are offered for, as each source told it, a line per listing, cheapest first:\n\n{}",
            markets.collect::<Vec<_>>().join("\n\n")
        ))
    }

    // the claim a model calls by this number, if it was given one: those of the reports first, then research's
    pub fn claim(&self, number: usize) -> Option<&'a Claim> {
        let reported = self.case.reports().iter().copied().flat_map(Report::claims);
        let guide = self.case.research().and_then(Research::guide).unwrap_or_default();
        let guided = guide.iter().flat_map(|line| line.sources());
        let assessments = self.case.research().map(Research::assessments).unwrap_or_default();
        let judged = assessments.iter().flat_map(|assessment| assessment.judged());
        let mut claims = reported.chain(guided).chain(judged.filter_map(Judged::source));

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
            "{} things:\n\n{things}\n\nThat was all of them. Write in the language of \"{}\" and of what they \
             need, whatever language the texts are in.",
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

// a claim as a model reads it: what is said, by whom and when
pub fn said(claim: &Claim) -> String {
    match claim.when() {
        Some(when) => format!("{} ({}, {when})", claim.says(), claim.who()),
        None => format!("{} ({})", claim.says(), claim.who()),
    }
}

// how a thing stands on a need, as a model reads it
pub fn verdict(judged: &Judged) -> String {
    match judged.why() {
        "" => judged.meets().name().to_owned(),
        why => format!("{}, {why}", judged.meets().name()),
    }
}

// things left out for one reason, as a model answers it
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeftOutIn {
    why: String,
    numbers: Vec<usize>,
}
