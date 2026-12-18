use async_trait::async_trait;
use llm::{Llm, Prompt};
use serde::Deserialize;
use serde_json::{Value, json};
use shopper_actions::models::{Dossier, ModelError, Researcher};
use shopper_domain::goal::Weight;
use shopper_domain::market::NamedSegment;
use shopper_domain::report::{Claim, Report};
use shopper_domain::research::{Conclusion, GuideLine, Lookups, Research, Researched};

use crate::wire::{CheckIn, InquiryIn, SegmentIn, WantIn, notes_schema};

// what research is and what an order holds: the same for every round, so the model reads it from cache
const INSTRUCTIONS: &str = include_str!("research.md");
const ORDER_CONTENT: &str = include_str!("../../../../docs/order-content.md");

// a model that finds out in rounds which things would do for what matters to a person, by what others say of them and
// what they cost
pub struct LlmResearcher {
    llm: Box<dyn Llm>,
}

impl LlmResearcher {
    pub fn new(llm: Box<dyn Llm>) -> Self {
        Self { llm }
    }
}

#[async_trait]
impl Researcher for LlmResearcher {
    async fn research(&self, dossier: &Dossier<'_>) -> Result<Researched, ModelError> {
        let failed = |reason: String| ModelError::new("research what would do", &reason);

        let text = DossierText::new(dossier);
        let prompt = Prompt::new(
            INSTRUCTIONS.to_owned(),
            ORDER_CONTENT.to_owned(),
            text.text(),
            ResearchedIn::schema(dossier.is_last()),
        );
        let answered = self.llm.answer(&prompt).await;
        let answered = answered.map_err(|error| failed(error.to_string()))?;
        let researched = serde_json::from_str::<ResearchedIn>(&answered)
            .map_err(|error| failed(format!("its answer doesn't read: {error}")))?;

        researched.researched(&text, dossier.is_last()).map_err(failed)
    }
}

// a round's dossier as the model reads it: each claim by its number among all of them, as the guide cites it
struct DossierText<'a> {
    dossier: &'a Dossier<'a>,
}

impl<'a> DossierText<'a> {
    fn new(dossier: &'a Dossier<'a>) -> Self {
        Self { dossier }
    }

    fn text(&self) -> String {
        let goal = self.dossier.goal();
        let round = self.dossier.round();

        let checks = goal.checks().iter().map(|check| {
            let weight = match check.weight() {
                Weight::Safety => "safety",
                Weight::Must => "must",
                Weight::Nice => "nice",
            };
            format!("- {} ({weight})", check.what())
        });
        let checks = match checks.collect::<Vec<_>>().as_slice() {
            [] => "No checks are set yet.".to_owned(),
            checks => format!("The checks set so far:\n{}", checks.join("\n")),
        };
        let notes = match goal.notes() {
            "" => "No notes are kept yet.".to_owned(),
            notes => format!("The notes kept so far: {notes}"),
        };
        let rounds = match self.dossier.is_last() {
            true => format!(
                "This is round {round} of {}, the last: conclude.",
                Research::LAST_ROUND
            ),
            false => format!("This is round {round} of {}.", Research::LAST_ROUND),
        };

        let asked = goal.inquiries().iter().map(|inquiry| {
            let questions = inquiry.questions().iter().map(|question| format!("  - {question}"));
            format!(
                "- {}:\n{}",
                inquiry.about(),
                questions.collect::<Vec<_>>().join("\n")
            )
        });
        let asked = match asked.collect::<Vec<_>>().as_slice() {
            [] => "Nothing was asked of the web yet.".to_owned(),
            asked => format!("Asked of the web so far:\n{}", asked.join("\n")),
        };

        let mut found = vec!["What the web said, each claim by its number:".to_owned()];
        let mut number = 0;
        for report in self.dossier.reports() {
            found.push(format!("\nOf {}:", report.about()));

            for answered in report.answers() {
                found.push(format!("- {}", answered.question()));
                if answered.claims().is_empty() {
                    found.push("  Nothing was found on it.".to_owned());
                }

                for claim in answered.claims() {
                    number += 1;
                    let when = claim.when().map(|when| format!(", {when}")).unwrap_or_default();
                    found.push(format!(
                        "  [{number}] {} ({}{when})",
                        claim.says(),
                        claim.who()
                    ));
                }
            }
        }
        let found = match self.dossier.reports() {
            [] => "The web has said nothing yet.".to_owned(),
            _ => found.join("\n"),
        };

        let markets = self.dossier.markets().iter().map(|market| {
            format!(
                "The market of {}:\n{}",
                market.names().join(", "),
                market.text().text()
            )
        });
        let markets = match markets.collect::<Vec<_>>().as_slice() {
            [] => "No market was told yet.".to_owned(),
            markets => format!(
                "What such things are offered for, as marketplaces told it, a line per listing, cheapest first:\n\n{}",
                markets.join("\n\n")
            ),
        };

        format!(
            "They are after: {}\n\nWhat matters to them: {}\n\n{checks}\n\n{notes}\n\n{rounds}\n\n{asked}\n\n{found}\
             \n\n{markets}",
            goal.title(),
            goal.brief()
        )
    }

    // the claim the model calls by this number, if it was given one
    fn claim(&self, number: usize) -> Option<&'a Claim> {
        let mut claims = self.dossier.reports().iter().copied().flat_map(Report::claims);

        claims.nth(number.checked_sub(1)?)
    }
}

// a round's answer: more to find out, or what would do and why
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResearchedIn {
    #[serde(default)]
    look_up: Vec<InquiryIn>,
    #[serde(default)]
    markets: Vec<NamedSegmentIn>,
    conclusion: Option<ConclusionIn>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NamedSegmentIn {
    name: String,
    segment: SegmentIn,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConclusionIn {
    guide: Vec<GuideLineIn>,
    wants: Vec<WantIn>,
    checks: Vec<CheckIn>,
    notes: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GuideLineIn {
    says: String,
    claims: Vec<usize>,
}

impl ResearchedIn {
    // the last round can only conclude
    fn schema(is_last: bool) -> Value {
        let conclusion = json!({
            "type": "object",
            "properties": {
                "guide": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "says": { "type": "string" },
                            "claims": {
                                "type": "array",
                                "items": { "type": "integer" },
                                "description": "The numbers of the claims it rests on."
                            }
                        },
                        "required": ["says", "claims"],
                        "additionalProperties": false
                    },
                    "description": "Why these, a line each, as the person reads it."
                },
                "wants": {
                    "type": "array",
                    "items": WantIn::schema(),
                    "minItems": 1,
                    "description": "The things that would do, best first, each searched for by its own name."
                },
                "checks": CheckIn::list_schema(),
                "notes": notes_schema()
            },
            "required": ["guide", "wants", "checks", "notes"],
            "additionalProperties": false
        });
        if is_last {
            return json!({
                "type": "object",
                "properties": { "conclusion": conclusion },
                "required": ["conclusion"],
                "additionalProperties": false
            });
        }

        let market = json!({
            "type": "object",
            "properties": {
                "name": {
                    "type": "string",
                    "description": "What it is a market of, in a few words of the person's language: \"Toyota \
                                    Highlander 2019-2022\"."
                },
                "segment": SegmentIn::schema()
            },
            "required": ["name", "segment"],
            "additionalProperties": false
        });

        json!({
            "type": "object",
            "properties": {
                "look_up": {
                    "type": "array",
                    "items": InquiryIn::schema(),
                    "description": "What to find out on the web for the next round."
                },
                "markets": {
                    "type": "array",
                    "items": market,
                    "description": "The markets to read in the next round."
                },
                "conclusion": {
                    "anyOf": [conclusion, { "type": "null" }],
                    "description": "What would do and why, once you can stand behind it; null while there is more \
                                    to find out."
                }
            },
            "required": ["look_up", "markets", "conclusion"],
            "additionalProperties": false
        })
    }

    fn researched(self, text: &DossierText<'_>, is_last: bool) -> Result<Researched, String> {
        if let Some(conclusion) = self.conclusion {
            let guide = conclusion.guide.iter().map(|line| {
                let sources = line.claims.iter().filter_map(|number| text.claim(*number));
                GuideLine::new(line.says.trim(), sources.cloned().collect())
            });
            let wants = conclusion.wants.iter().map(WantIn::want).collect::<Result<Vec<_>, _>>();
            let wants =
                wants.map_err(|error| format!("a want it concludes with doesn't read: {error}"))?;
            if wants.is_empty() {
                return Err("it concludes with nothing to look for".to_owned());
            }

            return Ok(Researched::Concluded(Conclusion::new(
                guide.collect(),
                wants,
                conclusion.checks.iter().map(CheckIn::check).collect(),
                conclusion.notes.trim(),
            )));
        }

        if is_last {
            return Err("it asks for more in the last round, which can only conclude".to_owned());
        }

        let markets = self.markets.iter().map(|market| {
            let segment = market.segment.segment()?;
            Ok(NamedSegment::new(market.name.trim(), segment))
        });
        let markets = markets.collect::<Result<Vec<_>, serde_json::Error>>();
        let markets =
            markets.map_err(|error| format!("a market it asks for doesn't read: {error}"))?;
        let inquiries = self.look_up.iter().map(InquiryIn::inquiry).collect::<Vec<_>>();
        if inquiries.is_empty() && markets.is_empty() {
            return Err("it neither concludes nor asks for anything".to_owned());
        }

        Ok(Researched::More(Lookups::new(inquiries, markets)))
    }
}

#[cfg(test)]
mod tests {
    use llm::LlmError;
    use shopper_actions::models::SegmentMarket;
    use shopper_domain::goal::{Check, Goal, NewInquiry, NewWant, Terms};
    use shopper_domain::market::{MarketText, Segment};
    use shopper_domain::report::Answered;
    use std::sync::Arc;

    use tokio::sync::Mutex;

    use super::*;

    // answers as it was told to, and keeps what it was asked
    struct ScriptedModel {
        answer: &'static str,
        asked: Arc<Mutex<Vec<Prompt>>>,
    }

    impl ScriptedModel {
        fn new(answer: &'static str) -> Self {
            Self {
                answer,
                asked: Arc::default(),
            }
        }
    }

    #[async_trait]
    impl Llm for ScriptedModel {
        async fn answer(&self, prompt: &Prompt) -> Result<String, LlmError> {
            self.asked.lock().await.push(prompt.clone());

            Ok(self.answer.to_owned())
        }
    }

    fn sofa_goal() -> Goal {
        let lasting = NewInquiry::new("Sofas for dogs", &["Which last?".to_owned()]);
        let checks = vec![Check::new("No sharp edges", Weight::Safety)];

        Goal::new(
            "A sofa that lasts",
            "A family with a big dog",
            &[],
            &[lasting],
            checks,
            "",
        )
        .unwrap()
    }

    fn dog_report() -> Report {
        let url = "https://example.com/sofas/1";
        let leather = Claim::new("Leather takes claws best.", "Owners", None, url);
        let velvet = Claim::new("Velvet tears.", "A test", Some("Jan 2026"), url);

        Report::new(
            "Sofas for dogs",
            vec![Answered::new(
                "Which last?",
                Some("Leather."),
                vec![leather, velvet],
            )],
        )
    }

    #[tokio::test]
    async fn a_round_reads_all_that_was_found_by_number_and_its_guide_cites_the_claims_it_names() {
        let goal = sofa_goal();
        let report = dog_report();
        let market = MarketText::new("Sofas, on Big Shop.\n\nAED 500 · 1 · Old sofa");
        let dossier = Dossier::new(&goal, 2)
            .with_reports(vec![&report])
            .with_markets(vec![SegmentMarket::new(vec!["Sofa"], market)]);
        let model = ScriptedModel::new(
            r#"{
                "look_up": [], "markets": [],
                "conclusion": {
                    "guide": [{"says": " Leather lasts. ", "claims": [1, 9]}],
                    "wants": [{"name": "Leather sofa", "terms": {"want": "leather sofa"}, "segment": null}],
                    "checks": [{"what": "Scratch-proof", "weight": "must"}],
                    "notes": " A big dog "
                }
            }"#,
        );

        let asked = model.asked.clone();
        let researched = LlmResearcher::new(Box::new(model)).research(&dossier).await.unwrap();

        let asked = asked.lock().await;
        assert_eq!(
            asked[0].input(),
            "They are after: A sofa that lasts\n\n\
             What matters to them: A family with a big dog\n\n\
             The checks set so far:\n\
             - No sharp edges (safety)\n\n\
             No notes are kept yet.\n\n\
             This is round 2 of 4.\n\n\
             Asked of the web so far:\n\
             - Sofas for dogs:\n  \
             - Which last?\n\n\
             What the web said, each claim by its number:\n\n\
             Of Sofas for dogs:\n\
             - Which last?\n  \
             [1] Leather takes claws best. (Owners)\n  \
             [2] Velvet tears. (A test, Jan 2026)\n\n\
             What such things are offered for, as marketplaces told it, a line per listing, cheapest first:\n\n\
             The market of Sofa:\n\
             Sofas, on Big Shop.\n\n\
             AED 500 · 1 · Old sofa"
        );
        assert_eq!(
            researched,
            Researched::Concluded(Conclusion::new(
                vec![GuideLine::new(
                    "Leather lasts.",
                    report.claims().take(1).cloned().collect()
                )],
                vec![NewWant::new(
                    "Leather sofa",
                    Terms::new(r#"{"want":"leather sofa"}"#)
                )],
                vec![Check::new("Scratch-proof", Weight::Must)],
                "A big dog",
            ))
        );
    }

    #[tokio::test]
    async fn a_round_short_of_the_last_asks_for_more_and_the_last_can_only_conclude() {
        let goal = sofa_goal();
        let model = ScriptedModel::new(
            r#"{
                "look_up": [{"about": "Leather sofa", "questions": ["What breaks?"]}],
                "markets": [{"name": "Leather sofa", "segment": {"want": "leather sofa"}}],
                "conclusion": null
            }"#,
        );
        let asked = model.asked.clone();
        let researcher = LlmResearcher::new(Box::new(model));

        let first = researcher.research(&Dossier::new(&goal, 1)).await.unwrap();
        let last = researcher.research(&Dossier::new(&goal, Research::LAST_ROUND)).await;

        let asked = asked.lock().await;
        let required = asked.iter().map(|prompt| prompt.answer_schema()["required"].clone());
        assert_eq!(
            first,
            Researched::More(Lookups::new(
                vec![NewInquiry::new(
                    "Leather sofa",
                    &["What breaks?".to_owned()]
                )],
                vec![NamedSegment::new(
                    "Leather sofa",
                    Segment::new(r#"{"want":"leather sofa"}"#)
                )],
            ))
        );
        assert_eq!(
            last.unwrap_err().to_string(),
            "the model can't research what would do: it asks for more in the last round, which can only conclude"
        );
        assert_eq!(
            required.collect::<Vec<_>>(),
            [
                json!(["look_up", "markets", "conclusion"]),
                json!(["conclusion"])
            ]
        );
    }
}
