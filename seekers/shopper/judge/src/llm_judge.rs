use async_trait::async_trait;
use llm::{Llm, LlmError, Prompt};
use serde::Deserialize;
use serde_json::{Value, json};
use shopper_actions::judge::{Case, Judge, JudgeError};
use shopper_domain::judgment::{Mark, Opinion, Ruling};

// how the judge works, and what a request's terms are written in
const INSTRUCTIONS: &str = include_str!("instructions.md");
const ORDER_CONTENT: &str = include_str!("../../../../docs/order-content.md");

// a listing says what matters well before this many characters
const LONGEST_TEXT: usize = 20_000;

// a model reading an item against a request, text only
pub struct LlmJudge {
    llm: Box<dyn Llm>,
}

impl LlmJudge {
    pub fn new(llm: Box<dyn Llm>) -> Self {
        Self { llm }
    }

    // the request's part is the same for each of its items until another fits, so the model reads it from cache
    pub fn prompt(case: &Case<'_>) -> Prompt {
        let request = case.request();

        let notes = match request.notes() {
            "" => "They have no notes.".to_owned(),
            notes => format!("Their notes: {notes}"),
        };

        let examples = case.examples().iter().map(|judgment| {
            let pressed = match judgment.mark() {
                Some(Mark::Liked) => "✅",
                Some(Mark::Disliked) => "❌",
                None => "nothing on",
            };
            let title = judgment.sighting().title();

            match judgment.verdict() {
                Some(verdict) => format!("{pressed} {title}: {}", verdict.opinion().reason()),
                None => format!("{pressed} {title}"),
            }
        });
        let examples = match examples.collect::<Vec<_>>().as_slice() {
            [] => "They have pressed nothing yet.".to_owned(),
            pressed => format!("What they pressed, oldest first:\n{}", pressed.join("\n")),
        };

        let fitting = (1..).zip(case.fitting()).map(|(number, judgment)| {
            let title = judgment.sighting().title();

            match judgment.verdict() {
                Some(verdict) => {
                    format!("{number}. {title}: {}", verdict.opinion().recognized_by())
                }
                None => format!("{number}. {title}"),
            }
        });
        let fitting = match fitting.collect::<Vec<_>>().as_slice() {
            [] => "Nothing fits yet.".to_owned(),
            fitting => format!("What fits so far:\n{}", fitting.join("\n")),
        };

        let reference = format!(
            "The request's terms: {}\n\n{notes}\n\n{examples}\n\n{fitting}",
            request.terms().json()
        );

        let cut = |text: &str| text.chars().take(LONGEST_TEXT).collect::<String>();
        let thing = format!(
            "The thing to judge: {}\n\nIts text:\n{}",
            case.title(),
            cut(case.text())
        );
        let input = match case.earlier() {
            Some(earlier) => format!(
                "{thing}\n\nIts text before, when you last judged it:\n{}",
                cut(earlier)
            ),
            None => thing,
        };

        Prompt::new(
            format!("{INSTRUCTIONS}\n{ORDER_CONTENT}"),
            reference,
            input,
            OpinionIn::schema(),
        )
    }
}

#[async_trait]
impl Judge for LlmJudge {
    async fn judge(&self, case: &Case<'_>) -> Result<Opinion, JudgeError> {
        let answered = self.llm.answer(&Self::prompt(case)).await.map_err(|error| match error {
            LlmError::Unavailable { .. } => JudgeError::Unavailable {
                reason: error.to_string(),
            },
            LlmError::Declined { .. } | LlmError::Unusable { .. } => JudgeError::Unusable {
                reason: error.to_string(),
            },
        })?;

        let unusable = |reason: String| JudgeError::Unusable { reason };
        let opinion = serde_json::from_str::<OpinionIn>(&answered)
            .map_err(|error| unusable(format!("it doesn't read: {error}")))?;

        let ruling = match opinion.verdict {
            VerdictIn::Fits => Ruling::Fits,
            VerdictIn::Misses => Ruling::Misses,
            VerdictIn::Repeats => {
                let repeated = opinion
                    .repeats
                    .and_then(|number| number.checked_sub(1))
                    .and_then(|index| case.fitting().get(index));
                let Some(repeated) = repeated else {
                    return Err(unusable(format!(
                        "it repeats {:?}, which is none of the {} that fit",
                        opinion.repeats,
                        case.fitting().len()
                    )));
                };

                Ruling::Repeats(repeated.item())
            }
        };

        let reason = opinion.reason.trim();
        if reason.is_empty() {
            return Err(unusable("it gives no reason".to_owned()));
        }

        // nothing has changed about a thing that reads as it did, or was never read
        let change = opinion.change.as_deref().map(str::trim);
        let change = change.filter(|change| !change.is_empty() && case.earlier().is_some());

        Ok(Opinion::new(
            ruling,
            reason,
            change,
            opinion.recognized_by.trim(),
        ))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpinionIn {
    verdict: VerdictIn,
    repeats: Option<usize>,
    reason: String,
    change: Option<String>,
    recognized_by: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum VerdictIn {
    Fits,
    Misses,
    Repeats,
}

impl OpinionIn {
    fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "verdict": { "type": "string", "enum": ["fits", "misses", "repeats"] },
                "repeats": { "anyOf": [{ "type": "integer" }, { "type": "null" }] },
                "reason": { "type": "string" },
                "change": { "anyOf": [{ "type": "string" }, { "type": "null" }] },
                "recognized_by": { "type": "string" }
            },
            "required": ["verdict", "repeats", "reason", "change", "recognized_by"],
            "additionalProperties": false
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use shopper_domain::judgment::{Judgment, Judgments};
    use shopper_domain::message::MessageNumber;
    use shopper_domain::people::TelegramId;
    use shopper_domain::request::{Request, Terms, TurnId};
    use shopper_domain::sighting::{FindingPlace, ItemId, Sighting, TextDigest};
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;

    struct ScriptedModel(Mutex<VecDeque<&'static str>>);

    #[async_trait]
    impl Llm for ScriptedModel {
        async fn answer(&self, _: &Prompt) -> Result<String, LlmError> {
            Ok(self.0.lock().unwrap().pop_front().unwrap().to_owned())
        }
    }

    fn sofa_request() -> Request {
        let john = TelegramId::new(100);
        let turn = TurnId::new(TelegramId::new(1), john, MessageNumber::new(8));

        Request::new(
            turn.request(1),
            john,
            Terms::new(r#"{"want":"sofa"}"#),
            "No leather",
        )
    }

    fn fitting_sofa(request: &Request, n: u64) -> Judgment {
        let place = FindingPlace::new(Uuid::from_u128(1), n);
        let sighting = Sighting::new(
            ItemId::unreferenced(place),
            place,
            datetime!(2026-01-05 10:00 UTC) + time::Duration::minutes(n as i64),
            &format!("Sofa {n}"),
            None,
            TextDigest::new("a sofa"),
        );
        let told_by = format!("number {n} of the big shop");
        let fits = Opinion::new(Ruling::Fits, "Grey, as you asked", None, &told_by);

        Judgment::new(request.id(), sighting).judged(fits, 1)
    }

    #[test]
    fn the_judge_is_given_the_request_with_what_was_pressed_and_fits_then_the_thing_now_and_before()
    {
        let request = sofa_request();
        let judgments = Judgments::new(vec![
            fitting_sofa(&request, 1).marked(Mark::Disliked),
            fitting_sofa(&request, 2).marked(Mark::Liked),
            fitting_sofa(&request, 3),
        ]);
        let new = fitting_sofa(&request, 4);
        let case = Case::new(
            &request,
            judgments.examples(request.id()),
            judgments.fitting(request.id(), new.item()),
            "Sofa 4",
            "400 AED",
            Some("500 AED"),
        );

        let prompt = LlmJudge::prompt(&case);

        assert_eq!(
            prompt.reference(),
            "The request's terms: {\"want\":\"sofa\"}\n\n\
             Their notes: No leather\n\n\
             What they pressed, oldest first:\n\
             ❌ Sofa 1: Grey, as you asked\n\
             ✅ Sofa 2: Grey, as you asked\n\n\
             What fits so far:\n\
             1. Sofa 2: number 2 of the big shop\n\
             2. Sofa 3: number 3 of the big shop"
        );
        assert_eq!(
            prompt.input(),
            "The thing to judge: Sofa 4\n\nIts text:\n400 AED\n\n\
             Its text before, when you last judged it:\n500 AED"
        );
    }

    #[tokio::test]
    async fn an_answer_is_read_only_when_it_makes_sense_of_the_case() {
        let request = sofa_request();
        let judgments = Judgments::new(vec![fitting_sofa(&request, 1), fitting_sofa(&request, 2)]);
        let second = judgments.fitting(request.id(), fitting_sofa(&request, 9).item())[1].item();
        let model = ScriptedModel(Mutex::new(VecDeque::from([
            r#"{"verdict":"repeats","repeats":2,"reason":" The same sofa ","change":"Down to 400 AED","recognized_by":"3 seats"}"#,
            r#"{"verdict":"repeats","repeats":3,"reason":"The same sofa","change":null,"recognized_by":"3 seats"}"#,
            r#"{"verdict":"fits","repeats":null,"reason":" ","change":null,"recognized_by":"3 seats"}"#,
            "A fine sofa",
        ])));
        let judge = LlmJudge::new(Box::new(model));
        let case = Case::new(
            &request,
            Vec::new(),
            judgments.fitting(request.id(), fitting_sofa(&request, 9).item()),
            "Sofa 9",
            "400 AED",
            None,
        );

        let mut read = Vec::new();
        for _ in 0..4 {
            read.push(judge.judge(&case).await.map_err(|error| error.to_string()));
        }

        let unusable = |reason: &str| Err(format!("the judge's answer can't be used: {reason}"));
        assert_eq!(
            read,
            [
                Ok(Opinion::new(
                    Ruling::Repeats(second),
                    "The same sofa",
                    None,
                    "3 seats"
                )),
                unusable("it repeats Some(3), which is none of the 2 that fit"),
                unusable("it gives no reason"),
                unusable("it doesn't read: expected value at line 1 column 1"),
            ]
        );
    }
}
