use async_trait::async_trait;
use counterparty_domain::report::{Inquiry, Report};
use llm::Prompt;
use llm::web::WebLlm;
use openweb_actions::researcher::{ResearchError, Researcher};
use openweb_domain::pages::Pages;

use crate::answered::Answered;

const INSTRUCTIONS: &str = include_str!("instructions.md");

// each search is paid for and waited for, so an inquiry has this many whatever it asks
const MOST_SEARCHES: usize = 5;

pub struct LlmResearcher<'a> {
    model: &'a dyn WebLlm,
}

impl<'a> LlmResearcher<'a> {
    pub fn new(model: &'a dyn WebLlm) -> Self {
        Self { model }
    }
}

#[async_trait]
impl Researcher for LlmResearcher<'_> {
    async fn research(&self, inquiry: &Inquiry) -> Result<Report, ResearchError> {
        let questions = inquiry
            .questions()
            .iter()
            .zip(1..)
            .map(|(question, number)| format!("{number}. {question}"))
            .collect::<Vec<_>>();

        let prompt = Prompt::new(
            INSTRUCTIONS.to_owned(),
            format!("You have {MOST_SEARCHES} searches at most."),
            format!(
                "The thing: {}\n\nQuestions:\n{}",
                inquiry.about(),
                questions.join("\n")
            ),
            Answered::schema(questions.len()),
        );

        let answer = self
            .model
            .answer_from_web(&prompt, MOST_SEARCHES)
            .await
            .map_err(|error| ResearchError::new(&error.to_string()))?;
        let answered = serde_json::from_str::<Answered>(answer.text()).map_err(|error| {
            ResearchError::new(&format!("the model's answer is not the schema: {error}"))
        })?;

        let pages = Pages::new(answer.pages());
        let report = Report::new(inquiry, &answered.proposed(), &pages)?;

        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Mutex;

    use counterparty_domain::report::Claim;
    use llm::LlmError;
    use llm::web::WebAnswer;

    use super::*;

    #[derive(Default)]
    struct ScriptedModel {
        asked: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl WebLlm for ScriptedModel {
        async fn answer_from_web(&self, prompt: &Prompt, _: usize) -> Result<WebAnswer, LlmError> {
            self.asked.lock().unwrap().push(prompt.input().to_owned());

            let text = r#"{"1":{"claims":[],"in_short":""},"2":{"claims":[
                {"page":"https://a.test/1","says":"The wheel squeaks.","who":"owners","when":null},
                {"page":"https://made-up.test/2","says":"The brake fails.","who":"owners","when":null}
            ],"in_short":"The wheel."}}"#;

            Ok(WebAnswer::new(
                text,
                BTreeSet::from(["https://a.test/1".to_owned()]),
            ))
        }
    }

    #[tokio::test]
    async fn questions_are_asked_by_number_and_claims_come_back_to_them() {
        let model = ScriptedModel::default();
        let questions = ["Was it recalled?", "What breaks?"].map(str::to_owned);
        let inquiry = Inquiry::new("Big stroller", &questions);

        let report = LlmResearcher::new(&model).research(&inquiry).await.unwrap();

        assert_eq!(
            *model.asked.lock().unwrap(),
            ["The thing: Big stroller\n\nQuestions:\n1. Was it recalled?\n2. What breaks?"]
        );
        assert_eq!(report.answers()[0].claims(), []);
        assert_eq!(report.answers()[1].in_short(), Some("The wheel."));
        assert_eq!(
            report.answers()[1].claims(),
            [Claim::new(
                "The wheel squeaks.",
                "owners",
                None,
                "https://a.test/1"
            )]
        );
    }
}
