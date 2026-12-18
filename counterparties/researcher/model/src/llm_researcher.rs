use async_trait::async_trait;
use llm::{Llm, Prompt};
use order_content::terms::{SegmentIn, TermsIn};
use researcher_actions::researcher::{ResearchError, Researcher};
use researcher_domain::brief::{Check, Weight};
use researcher_domain::conclusion::{Conclusion, GuideLine, Researched, Want};
use researcher_domain::dossier::Dossier;
use researcher_domain::lookups::{Inquiry, Lookups, Market};
use researcher_domain::rounds::Rounds;
use serde::Deserialize;
use serde_json::{Value, json};

// what research is and what an order holds: the same for every round, so the model reads it from cache
const INSTRUCTIONS: &str = include_str!("research.md");
const ORDER_CONTENT: &str = include_str!("../../../../docs/order-content.md");

// a model that finds out in rounds which things would do for what matters to someone, by what others say of them and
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
    async fn research(&self, dossier: &Dossier) -> Result<Researched, ResearchError> {
        let is_last = dossier.round().is_last();
        let prompt = Prompt::new(
            INSTRUCTIONS.to_owned(),
            ORDER_CONTENT.to_owned(),
            DossierText::new(dossier).text(),
            ResearchedIn::schema(is_last),
        );
        let answered = self.llm.answer(&prompt).await;
        let answered = answered.map_err(|error| ResearchError::new(&error.to_string()))?;
        let researched = serde_json::from_str::<ResearchedIn>(&answered).map_err(|error| {
            ResearchError::new(&format!("the model's answer doesn't read: {error}"))
        })?;

        researched.researched(dossier).map_err(|reason| ResearchError::new(&reason))
    }
}

// a round's dossier as the model reads it: each claim by its number among all of them, as the guide cites it
struct DossierText<'a> {
    dossier: &'a Dossier,
}

impl<'a> DossierText<'a> {
    fn new(dossier: &'a Dossier) -> Self {
        Self { dossier }
    }

    fn text(&self) -> String {
        let brief = self.dossier.brief();
        let round = self.dossier.round();

        let checks = brief
            .checks()
            .iter()
            .map(|check| format!("- {} ({})", check.what(), check.weight().name()));
        let checks = match checks.collect::<Vec<_>>().as_slice() {
            [] => "No checks are set yet.".to_owned(),
            checks => format!("The checks set so far:\n{}", checks.join("\n")),
        };
        let notes = match brief.notes() {
            "" => "No notes are kept yet.".to_owned(),
            notes => format!("The notes kept so far: {notes}"),
        };
        let matters = match brief.brief() {
            "" => "They said nothing more of what matters to them.".to_owned(),
            matters => format!("What matters to them: {matters}"),
        };
        let rounds = match round.is_last() {
            true => format!(
                "This is round {} of {}, the last: conclude.",
                round.number(),
                Rounds::LAST
            ),
            false => format!("This is round {} of {}.", round.number(), Rounds::LAST),
        };

        let asked = self.dossier.asked();
        let inquiries = asked.inquiries().iter().map(|inquiry| {
            let questions = inquiry.questions().iter().map(|question| format!("  - {question}"));
            format!(
                "- {}:\n{}",
                inquiry.about(),
                questions.collect::<Vec<_>>().join("\n")
            )
        });
        let inquiries = match inquiries.collect::<Vec<_>>().as_slice() {
            [] => "Nothing was asked of the web yet.".to_owned(),
            inquiries => format!("Asked of the web so far:\n{}", inquiries.join("\n")),
        };
        let markets_asked = asked.markets().iter().map(|market| format!("- {}", market.name()));
        let markets_asked = match markets_asked.collect::<Vec<_>>().as_slice() {
            [] => "No market was asked for yet.".to_owned(),
            markets => format!("Markets asked for so far:\n{}", markets.join("\n")),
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
        let found = match self.dossier.reports().as_slice() {
            [] => "The web has said nothing yet.".to_owned(),
            _ => found.join("\n"),
        };

        let markets = self.dossier.markets().into_iter().map(|market| market.text().to_owned());
        let markets = match markets.collect::<Vec<_>>().as_slice() {
            [] => "No market was told yet.".to_owned(),
            markets => format!(
                "What such things are offered for, as marketplaces told it, a line per listing, cheapest first:\n\n{}",
                markets.join("\n\n")
            ),
        };

        format!(
            "They are after: {}\n\n{matters}\n\n{checks}\n\n{notes}\n\n{rounds}\n\n{inquiries}\n\n{markets_asked}\
             \n\n{found}\n\n{markets}",
            brief.want()
        )
    }
}

// a round's answer: more to find out, or what would do and why
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResearchedIn {
    #[serde(default)]
    look_up: Vec<InquiryIn>,
    #[serde(default)]
    markets: Vec<MarketIn>,
    conclusion: Option<ConclusionIn>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InquiryIn {
    about: String,
    questions: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MarketIn {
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WantIn {
    name: String,
    terms: TermsIn,
    segment: Option<SegmentIn>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckIn {
    what: String,
    weight: WeightIn,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum WeightIn {
    Safety,
    Must,
    Nice,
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
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": {
                                "type": "string",
                                "description": "What people call this thing, in a word or three, as they will see \
                                                it: \"Yoyo 3\"."
                            },
                            "terms": TermsIn::schema(),
                            "segment": { "anyOf": [SegmentIn::schema(), { "type": "null" }] }
                        },
                        "required": ["name", "terms", "segment"],
                        "additionalProperties": false
                    },
                    "minItems": 1,
                    "description": "The things that would do, best first, each searched for by its own name."
                },
                "checks": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "what": { "type": "string" },
                            "weight": { "type": "string", "enum": ["safety", "must", "nice"] }
                        },
                        "required": ["what", "weight"],
                        "additionalProperties": false
                    },
                    "description": "What a careful buyer who knows the subject would verify of each thing found, 2 \
                                    to 6 of them, the weightiest first, a few words each, in the person's language. \
                                    Each is so or isn't: \"free of latex and BPA\", \"GCC specs, not an import\", \
                                    \"accident-free\". `safety` is what could hurt someone, `must` is what makes it \
                                    useless if it fails, `nice` is the rest. The whole list."
                },
                "notes": {
                    "type": "string",
                    "description": "What else matters to them, in plain words, for whoever chooses among the things \
                                    found: who it is for, what they like and dislike, and why. Websites never see it. \
                                    Don't repeat the terms or the checks in it. The whole of it."
                }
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

        let inquiry = json!({
            "type": "object",
            "properties": {
                "about": {
                    "type": "string",
                    "description": "The model with its maker, or the kind of thing, as it would be searched for: \
                                    \"Stokke Yoyo 3 stroller\", \"pacifier for a newborn\"."
                },
                "questions": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "What to find out, 2 to 4 questions, short, in the person's language, since they \
                                    read them with the answers."
                }
            },
            "required": ["about", "questions"],
            "additionalProperties": false
        });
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
                    "items": inquiry,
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

    fn researched(self, dossier: &Dossier) -> Result<Researched, String> {
        let is_last = dossier.round().is_last();

        if let Some(conclusion) = self.conclusion {
            let guide = conclusion.guide.iter().map(|line| {
                let sources = line.claims.iter().filter_map(|number| dossier.claim(*number));
                GuideLine::new(&line.says, sources.cloned().collect())
            });
            let wants = conclusion.wants.iter().map(|want| {
                let segment = want.segment.as_ref().map(SegmentIn::json).transpose()?;
                Ok(Want::new(
                    &want.name,
                    &want.terms.json()?,
                    segment.as_deref(),
                ))
            });
            let wants = wants.collect::<Result<Vec<_>, serde_json::Error>>();
            let wants =
                wants.map_err(|error| format!("a want it concludes with doesn't read: {error}"))?;
            if wants.is_empty() {
                return Err("it concludes with nothing to look for".to_owned());
            }
            let checks = conclusion.checks.iter().map(|check| {
                let weight = match check.weight {
                    WeightIn::Safety => Weight::Safety,
                    WeightIn::Must => Weight::Must,
                    WeightIn::Nice => Weight::Nice,
                };
                Check::new(&check.what, weight)
            });

            return Ok(Researched::Concluded(Conclusion::new(
                guide.collect(),
                wants,
                checks.collect(),
                &conclusion.notes,
            )));
        }

        if is_last {
            return Err("it asks for more in the last round, which can only conclude".to_owned());
        }

        let markets = self.markets.iter().map(|market| {
            let segment = market.segment.json()?;
            Ok(Market::new(&market.name, &segment))
        });
        let markets = markets.collect::<Result<Vec<_>, serde_json::Error>>();
        let markets =
            markets.map_err(|error| format!("a market it asks for doesn't read: {error}"))?;
        let inquiries =
            self.look_up.iter().map(|inquiry| Inquiry::new(&inquiry.about, &inquiry.questions));
        let lookups = Lookups::new(inquiries.collect(), markets);
        if lookups.is_empty() {
            return Err("it neither concludes nor asks for anything".to_owned());
        }

        Ok(Researched::More(lookups))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use llm::LlmError;
    use researcher_domain::brief::Brief;
    use researcher_domain::dossier::{Answered, Claim, Found, MarketText, Report};
    use researcher_domain::rounds::Round;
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

    fn sofa_brief() -> Brief {
        let checks = vec![Check::new("No sharp edges", Weight::Safety)];

        Brief::new("A sofa that lasts", "A family with a big dog", checks, "")
    }

    #[tokio::test]
    async fn a_round_reads_all_that_was_found_by_number_and_its_guide_cites_the_claims_it_names() {
        let url = "https://example.com/sofas/1";
        let leather = Claim::new("Leather takes claws best.", "Owners", None, url);
        let velvet = Claim::new("Velvet tears.", "A test", Some("Jan 2026"), url);
        let answered = Answered::new(
            "Which last?",
            Some("Leather."),
            vec![leather.clone(), velvet],
        );
        let report = Report::new("Sofas for dogs", vec![answered]);
        let market = MarketText::new("Sofas, on Big Shop.\n\nAED 500 · 1 · Old sofa");
        let asked = Lookups::new(
            vec![Inquiry::new("Sofas for dogs", &["Which last?".to_owned()])],
            vec![Market::new("Sofa", r#"{"want":"sofa"}"#)],
        );
        let found = vec![Found::Report(report), Found::Market(market)];
        let dossier = Dossier::new(&sofa_brief(), Round::new(2, false), asked, found);
        let model = ScriptedModel::new(
            r#"{
                "look_up": [], "markets": [],
                "conclusion": {
                    "guide": [{"says": " Leather lasts. ", "claims": [1, 9]}],
                    "wants": [{"name": "Leather sofa", "terms": {"want": "leather sofa"}, "segment": null}],
                    "checks": [{"what": "Scratch-proof", "weight": "must"}],
                    "notes": "A big dog"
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
             Markets asked for so far:\n\
             - Sofa\n\n\
             What the web said, each claim by its number:\n\n\
             Of Sofas for dogs:\n\
             - Which last?\n  \
             [1] Leather takes claws best. (Owners)\n  \
             [2] Velvet tears. (A test, Jan 2026)\n\n\
             What such things are offered for, as marketplaces told it, a line per listing, cheapest first:\n\n\
             Sofas, on Big Shop.\n\n\
             AED 500 · 1 · Old sofa"
        );
        assert_eq!(
            researched,
            Researched::Concluded(Conclusion::new(
                vec![GuideLine::new("Leather lasts.", vec![leather])],
                vec![Want::new(
                    "Leather sofa",
                    r#"{"want":"leather sofa"}"#,
                    None
                )],
                vec![Check::new("Scratch-proof", Weight::Must)],
                "A big dog",
            ))
        );
    }

    #[tokio::test]
    async fn a_round_short_of_the_last_asks_for_more_and_the_last_can_only_conclude() {
        let model = ScriptedModel::new(
            r#"{
                "look_up": [{"about": "Leather sofa", "questions": ["What breaks?"]}],
                "markets": [{"name": "Leather sofa", "segment": {"want": "leather sofa"}}],
                "conclusion": null
            }"#,
        );
        let asked = model.asked.clone();
        let researcher = LlmResearcher::new(Box::new(model));
        let first = Dossier::new(
            &sofa_brief(),
            Round::new(1, false),
            Lookups::default(),
            Vec::new(),
        );
        let last = Dossier::new(
            &sofa_brief(),
            Round::new(4, true),
            Lookups::default(),
            Vec::new(),
        );

        let more = researcher.research(&first).await.unwrap();
        let refused = researcher.research(&last).await;

        let asked = asked.lock().await;
        let required = asked.iter().map(|prompt| prompt.answer_schema()["required"].clone());
        assert_eq!(
            more,
            Researched::More(Lookups::new(
                vec![Inquiry::new("Leather sofa", &["What breaks?".to_owned()])],
                vec![Market::new("Leather sofa", r#"{"want":"leather sofa"}"#)],
            ))
        );
        assert_eq!(
            refused.unwrap_err().to_string(),
            "a round of research went wrong: it asks for more in the last round, which can only conclude"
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
