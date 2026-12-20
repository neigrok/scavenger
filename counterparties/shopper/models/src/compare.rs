use async_trait::async_trait;
use llm::{Llm, Prompt};
use serde::Deserialize;
use serde_json::{Value, json};
use shopper_actions::models::{Case, Comparer, ModelError};
use shopper_domain::needs::{Judged, Meets};
use shopper_domain::picks::{Pick, Picks, Warning};

use crate::case_text::{CaseText, LeftOutIn};

const INSTRUCTIONS: &str = include_str!("compare.md");

// a model that reads a few things closely, each against the others
pub struct LlmComparer {
    llm: Box<dyn Llm>,
}

impl LlmComparer {
    // the longest listings met were a little shorter than this
    const LONGEST_TEXT: usize = 12_000;

    pub fn new(llm: Box<dyn Llm>) -> Self {
        Self { llm }
    }

    pub fn prompt(case: &Case<'_>) -> Prompt {
        let text = CaseText::new(case);
        let input = [
            text.reports(),
            text.research(),
            text.markets(),
            Some(text.things(Self::LONGEST_TEXT)),
        ];
        let input = input.into_iter().flatten().collect::<Vec<_>>().join("\n\n");

        Prompt::new(
            INSTRUCTIONS.to_owned(),
            text.goal(),
            input,
            ComparedIn::schema(),
        )
    }
}

#[async_trait]
impl Comparer for LlmComparer {
    async fn compare(&self, case: &Case<'_>) -> Result<Picks, ModelError> {
        let failed = |reason: String| ModelError::new("compare the few left", &reason);

        let answered = self.llm.answer(&Self::prompt(case)).await;
        let answered = answered.map_err(|error| failed(error.to_string()))?;
        let compared = serde_json::from_str::<ComparedIn>(&answered)
            .map_err(|error| failed(format!("its answer doesn't read: {error}")))?;

        let advice = compared.advice.trim();
        if advice.is_empty() {
            return Err(failed("it gives no advice".to_owned()));
        }

        let text = CaseText::new(case);
        let mut picks = Vec::<Pick>::new();
        for pick in &compared.picks {
            // a thing is advised once, and only one that was given
            let Some(candidate) = text.candidate(pick.number) else {
                continue;
            };
            if picks.iter().any(|picked| picked.candidate() == candidate) {
                continue;
            }

            // each need is judged once, and one the model passed over is one nobody says anything of
            let judged = (1..).zip(case.goal().needs()).map(|(number, need)| {
                let Some(judged) = pick.needs.iter().find(|judged| judged.need == number) else {
                    return Judged::new(need, Meets::Unknown, "");
                };
                let meets = match judged.meets {
                    MeetsIn::Yes => Meets::Yes,
                    MeetsIn::Partly => Meets::Partly,
                    MeetsIn::No => Meets::No,
                    MeetsIn::Unknown => Meets::Unknown,
                };
                let source = judged.claim.and_then(|number| text.claim(number)).cloned();

                Judged::new(need, meets, &judged.why).with_source(source)
            });
            let price = pick.price.as_deref().map(str::trim);
            let market = pick.market.as_deref().map(str::trim);
            let speaks_against = pick.speaks_against.as_deref().map(str::trim);

            let picked = Pick::new(candidate, pick.name.trim(), pick.speaks_for.trim())
                .with_price(price.filter(|price| !price.is_empty()))
                .with_market(market.filter(|market| !market.is_empty()))
                .with_speaks_against(speaks_against.filter(|against| !against.is_empty()))
                .with_judged(judged.collect());
            picks.push(picked);
        }

        let warnings = compared.warnings.iter().filter_map(|warning| {
            let claim = text.claim(warning.claim)?;

            Some(Warning::new(warning.text.trim(), claim.clone()))
        });

        Ok(
            Picks::new(advice, picks, text.passed_over(&compared.left_out))
                .with_warnings(warnings.collect()),
        )
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ComparedIn {
    advice: String,
    picks: Vec<PickIn>,
    left_out: Vec<LeftOutIn>,
    warnings: Vec<WarningIn>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WarningIn {
    text: String,
    claim: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PickIn {
    number: usize,
    name: String,
    price: Option<String>,
    market: Option<String>,
    speaks_for: String,
    speaks_against: Option<String>,
    needs: Vec<JudgedIn>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct JudgedIn {
    // its number in the list, from 1
    need: usize,
    meets: MeetsIn,
    why: String,
    // the number of the claim it rests on
    claim: Option<usize>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum MeetsIn {
    Yes,
    Partly,
    No,
    Unknown,
}

impl ComparedIn {
    fn schema() -> Value {
        let maybe_text = json!({ "anyOf": [{ "type": "string" }, { "type": "null" }] });

        json!({
            "type": "object",
            "properties": {
                "picks": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "number": { "type": "integer" },
                            "name": { "type": "string" },
                            "price": maybe_text,
                            "market": maybe_text,
                            "speaks_for": { "type": "string" },
                            "speaks_against": maybe_text,
                            "needs": {
                                "type": "array",
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "need": { "type": "integer" },
                                        "meets": {
                                            "type": "string",
                                            "enum": ["yes", "partly", "no", "unknown"]
                                        },
                                        "why": { "type": "string" },
                                        "claim": { "anyOf": [{ "type": "integer" }, { "type": "null" }] }
                                    },
                                    "required": ["need", "meets", "why", "claim"],
                                    "additionalProperties": false
                                }
                            }
                        },
                        "required": [
                            "number", "name", "price", "market", "speaks_for", "speaks_against", "needs"
                        ],
                        "additionalProperties": false
                    }
                },
                "left_out": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "why": { "type": "string" },
                            "numbers": { "type": "array", "items": { "type": "integer" } }
                        },
                        "required": ["why", "numbers"],
                        "additionalProperties": false
                    }
                },
                "warnings": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "text": { "type": "string" },
                            "claim": { "type": "integer" }
                        },
                        "required": ["text", "claim"],
                        "additionalProperties": false
                    }
                },
                "advice": { "type": "string" }
            },
            "required": ["picks", "left_out", "warnings", "advice"],
            "additionalProperties": false
        })
    }
}

#[cfg(test)]
mod tests {
    use llm::LlmError;
    use shopper_actions::models::SegmentMarket;
    use shopper_actions::models::Thing;
    use shopper_domain::candidate::CandidateNumber;
    use shopper_domain::market::MarketText;
    use shopper_domain::picks::PassedOver;
    use shopper_domain::report::Claim;
    use shopper_domain::research::{Assessment, Conclusion, GuideLine, Research};

    use super::*;
    use crate::testing::{sofa, sofa_goal, sofa_report};

    struct ScriptedModel(&'static str);

    #[async_trait]
    impl Llm for ScriptedModel {
        async fn answer(&self, _: &Prompt) -> Result<String, LlmError> {
            Ok(self.0.to_owned())
        }
    }

    #[test]
    fn a_case_is_written_as_the_goal_and_each_thing_with_what_it_was_found_for_and_if_it_is_new() {
        let goal = sofa_goal();
        let sofas = [sofa(11), sofa(12), sofa(13)];
        let grey = Thing::new(
            &sofas[0],
            vec![&goal.wants()[0]],
            "1.9 m, 400 AED".to_owned(),
        );
        let either = Thing::new(
            &sofas[1],
            goal.wants().iter().collect(),
            "900 AED".to_owned(),
        );
        let report = sofa_report();
        let review = Claim::new("Its frame is oak", "A review", None, "https://b.test/1");
        let wash = Claim::new("The cover zips off", "The maker", None, "https://b.test/2");
        let research = Research::new().concluded(&Conclusion::new(
            vec![GuideLine::new("Oak frames last longest", vec![review])],
            Vec::new(),
            vec![Assessment::new(
                "grey sofa",
                vec![
                    Judged::new(&goal.needs()[0], Meets::Unknown, ""),
                    Judged::new(&goal.needs()[1], Meets::Yes, "zips off").with_source(Some(wash)),
                ],
            )],
            goal.needs().to_vec(),
            "",
        ));
        let market = MarketText::new(
            "Sofas, in Dubai, on Big Shop.\n\nAED 400 · 1 · Old grey sofa\nAED 2,000 · 2 · New blue sofa",
        );
        let case = Case::new(&goal, vec![grey, either], vec![&sofas[2]])
            .with_reports(vec![&report])
            .with_research(Some(&research))
            .with_markets(vec![SegmentMarket::new(
                goal.wants().iter().map(|want| want.name()).collect(),
                market,
            )])
            .with_news(vec![sofas[1].number()]);

        let prompt = LlmComparer::prompt(&case);

        assert_eq!(
            prompt.reference(),
            "They are after: A sofa\n\n\
             Any of these would do:\n\
             1. grey sofa: {\"want\":\"grey sofa\"}\n\
             2. blue sofa: {\"want\":\"blue sofa\"}\n\n\
             What they need of it, and why:\n\
             1. (must) Fits a wall of 2 m, as the living room wall is 2 m\n\
             2. (nice to have) Washable cover\n\n\
             Their taste: No leather\n\n\
             They pressed ❌ on:\n\
             - Sofa 13"
        );
        assert_eq!(
            prompt.input(),
            "What is said of such things by others than their sellers:\n\n\
             Of Grey sofa:\n\
             - What breaks?\n  \
             [1] The legs come off. (owners on a forum)\n  \
             [2] 100 were recalled for it. (A recall, Jan 2026)\n\
             - Is it comfortable?\n  \
             Nothing was found on it.\n\n\
             What research found of such things, before any was looked for:\n\
             - Oak frames last longest\n  \
             [3] Its frame is oak (A review)\n\n\
             Of every grey sofa, need by need:\n\
             - Fits a wall of 2 m: unknown\n\
             - Washable cover: yes, zips off\n  \
             [4] The cover zips off (The maker)\n\n\
             What such things are offered for, as each source told it, a line per listing, cheapest first:\n\n\
             The market of grey sofa, blue sofa:\n\
             Sofas, in Dubai, on Big Shop.\n\n\
             AED 400 · 1 · Old grey sofa\n\
             AED 2,000 · 2 · New blue sofa\n\n\
             2 things:\n\n\
             #1 Sofa 11\nfound for: grey sofa\n1.9 m, 400 AED\n\n\
             #2 Sofa 12\nfound for: grey sofa, blue sofa\nnew: found after they were given the others\n900 AED\n\n\
             That was all of them. Write in the language of \"A sofa\" and of what they need, whatever language the \
             texts are in."
        );
    }

    #[tokio::test]
    async fn what_a_model_says_of_things_it_wasnt_given_is_let_go_and_the_rest_is_taken() {
        let goal = sofa_goal();
        let sofas = [sofa(11), sofa(12)];
        let things = sofas.iter().map(|sofa| {
            let wants = goal.wants().iter().collect();
            Thing::new(sofa, wants, "A sofa".to_owned())
        });
        let report = sofa_report();
        let case = Case::new(&goal, things.collect(), Vec::new()).with_reports(vec![&report]);

        let comparer = LlmComparer::new(Box::new(ScriptedModel(
            r#"{
                "advice": " I'd take the grey one. ",
                "picks": [
                    {
                        "number": 2, "name": "Grey sofa", "price": "900 AED",
                        "market": " 500 AED under 3 like ones ", "speaks_for": "It fits the wall",
                        "speaks_against": " ", "needs": [
                            {"need": 1, "meets": "yes", "why": " 1.9 m wide ", "claim": 1},
                            {"need": 3, "meets": "no", "why": "Leather", "claim": null},
                            {"need": 1, "meets": "no", "why": "Too wide", "claim": null}
                        ]
                    },
                    {
                        "number": 9, "name": "Red sofa", "price": null, "market": null, "speaks_for": "It is red",
                        "speaks_against": null, "needs": []
                    }
                ],
                "left_out": [{"why": "Too wide", "numbers": [1, 8]}, {"why": "Sold", "numbers": [7]}],
                "warnings": [
                    {"text": "Look at the legs. ", "claim": 2}, {"text": "It burns.", "claim": 0},
                    {"text": "It sinks.", "claim": 3}
                ]
            }"#,
        )));

        let picks = comparer.compare(&case).await.unwrap();

        let claims = report.claims().collect::<Vec<_>>();
        let grey = Pick::new(CandidateNumber::new(12), "Grey sofa", "It fits the wall")
            .with_price(Some("900 AED"))
            .with_market(Some("500 AED under 3 like ones"))
            .with_judged(vec![
                Judged::new(&goal.needs()[0], Meets::Yes, "1.9 m wide")
                    .with_source(Some(claims[0].clone())),
                Judged::new(&goal.needs()[1], Meets::Unknown, ""),
            ]);
        let too_wide = PassedOver::new("Too wide", vec![CandidateNumber::new(11)]);
        assert_eq!(
            picks,
            Picks::new("I'd take the grey one.", vec![grey], vec![too_wide])
                .with_warnings(vec![Warning::new("Look at the legs.", claims[1].clone())])
        );
    }
}
