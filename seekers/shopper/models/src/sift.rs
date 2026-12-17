use async_trait::async_trait;
use futures_util::future::try_join_all;
use llm::{Llm, Prompt};
use serde::Deserialize;
use serde_json::{Value, json};
use shopper_actions::models::{Case, ModelError, Sifter};
use shopper_domain::picks::{Fit, Glance};

use crate::case_text::CaseText;

const INSTRUCTIONS: &str = include_str!("sift.md");

// a fast model that goes through all that was found, a portion at a time and the portions side by side
pub struct LlmSifter {
    llm: Box<dyn Llm>,
}

impl LlmSifter {
    // a title and this much of a text tell whether a thing is worth a close look
    const LONGEST_TEXT: usize = 2_500;
    // few enough to go through in three seconds, and enough to tell a fair price by the others
    const PORTION: usize = 15;

    pub fn new(llm: Box<dyn Llm>) -> Self {
        Self { llm }
    }

    async fn glance(&self, portion: &CaseText<'_>) -> Result<Vec<Glance>, ModelError> {
        let failed = |reason: String| ModelError::new("sift what was found", &reason);

        let prompt = Prompt::new(
            INSTRUCTIONS.to_owned(),
            portion.goal(),
            portion.things(Self::LONGEST_TEXT),
            SiftedIn::schema(),
        );
        let answered = self.llm.answer(&prompt).await;
        let answered = answered.map_err(|error| failed(error.to_string()))?;
        let sifted = serde_json::from_str::<SiftedIn>(&answered)
            .map_err(|error| failed(format!("its answer doesn't read: {error}")))?;

        let mut glances = Vec::<Glance>::new();
        for thing in &sifted.things {
            // a thing is looked at once, and only one that was given
            let Some(candidate) = portion.candidate(thing.number) else {
                continue;
            };
            if glances.iter().any(|glance| glance.candidate() == candidate) {
                continue;
            }

            glances.push(Glance::new(
                candidate,
                Fit::new(thing.fit),
                thing.why.trim(),
            ));
        }

        if glances.is_empty() {
            return Err(failed("it says nothing of what it was given".to_owned()));
        }

        Ok(glances)
    }
}

#[async_trait]
impl Sifter for LlmSifter {
    async fn sift(&self, case: &Case<'_>) -> Result<Vec<Glance>, ModelError> {
        let portions = CaseText::portions(case, Self::PORTION);
        let glances = try_join_all(portions.iter().map(|portion| self.glance(portion))).await?;

        Ok(glances.concat())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SiftedIn {
    things: Vec<GlanceIn>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GlanceIn {
    number: usize,
    why: String,
    fit: u8,
}

impl SiftedIn {
    // the reason is written before the fit, so that the fit follows from it
    fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "things": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "number": { "type": "integer" },
                            "why": { "type": "string" },
                            "fit": { "type": "integer", "enum": [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10] }
                        },
                        "required": ["number", "why", "fit"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["things"],
            "additionalProperties": false
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use llm::LlmError;
    use shopper_actions::models::Thing;
    use shopper_domain::candidate::CandidateNumber;

    use super::*;
    use crate::testing::{sofa, sofa_goal};

    // likes the first of all it is given, and says something of a thing it wasn't given
    struct FirstLiked {
        given: Arc<Mutex<Vec<usize>>>,
    }

    #[async_trait]
    impl Llm for FirstLiked {
        async fn answer(&self, prompt: &Prompt) -> Result<String, LlmError> {
            let given = (1..).take_while(|place| prompt.input().contains(&format!("#{place} ")));
            let given = given.count();
            self.given.lock().unwrap().push(given);

            let things = (1..=given + 1).map(|place| match place {
                1 => json!({ "number": place, "why": " Fits the wall ", "fit": 9 }),
                _ => json!({ "number": place, "why": "Too wide", "fit": 2 }),
            });
            let things = things.chain([json!({ "number": 1, "why": "Again", "fit": 0 })]);

            Ok(json!({ "things": things.collect::<Vec<_>>() }).to_string())
        }
    }

    #[tokio::test]
    async fn many_things_are_gone_through_in_even_portions_and_each_is_told_of_by_its_own_number() {
        let goal = sofa_goal();
        let sofas = (101..=132).map(sofa).collect::<Vec<_>>();
        let things = sofas.iter().map(|sofa| {
            let wants = goal.wants().iter().collect();
            Thing::new(sofa, wants, "A sofa".to_owned())
        });
        let case = Case::new(&goal, things.collect(), Vec::new());
        let given = Arc::new(Mutex::new(Vec::new()));
        let model = FirstLiked {
            given: Arc::clone(&given),
        };

        let glances = LlmSifter::new(Box::new(model)).sift(&case).await.unwrap();

        let told_of = glances.iter().map(|glance| glance.candidate().value());
        let liked = glances.iter().filter(|glance| glance.fit().would_do()).cloned();
        let fits =
            |number: u32| Glance::new(CandidateNumber::new(number), Fit::new(9), "Fits the wall");
        assert_eq!(*given.lock().unwrap(), [11, 11, 10]);
        assert_eq!(told_of.collect::<Vec<_>>(), (101..=132).collect::<Vec<_>>());
        assert_eq!(liked.collect::<Vec<_>>(), [fits(101), fits(112), fits(123)]);
    }
}
