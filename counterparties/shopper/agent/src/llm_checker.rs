use async_trait::async_trait;
use llm::{Llm, Prompt};
use shopper_actions::purchases::checker::{Checker, CheckerError, Finalist};
use shopper_domain::buying::check::Checked;

use crate::purchase_wire::CheckedIn;

// a reader who sees one ad at a time, with what is believed of it, and never the ranking
pub struct LlmChecker<'a> {
    model: &'a dyn Llm,
}

impl<'a> LlmChecker<'a> {
    const INSTRUCTIONS: &'static str = include_str!("checker.md");

    pub fn new(model: &'a dyn Llm) -> Self {
        Self { model }
    }
}

#[async_trait]
impl Checker for LlmChecker<'_> {
    async fn check(&self, finalist: &Finalist<'_>) -> Result<Checked, CheckerError> {
        let judged = format!("What decides the purchase:\n{}", finalist.criteria.words());
        let known = finalist
            .dossier
            .known()
            .iter()
            .filter(|(variable, _)| !variable.is_worked_out())
            .map(|(variable, known)| format!("- {variable}: {}", known.value()))
            .collect::<Vec<_>>();
        let unsaid = finalist
            .criteria
            .variables()
            .into_iter()
            .filter(|variable| !variable.is_worked_out())
            .filter(|variable| finalist.dossier.value(variable).is_none())
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        let unsaid = match unsaid.as_slice() {
            [] => "none".to_owned(),
            unsaid => unsaid.join(", "),
        };
        let doubts = match finalist.dossier.doubts() {
            [] => "none".to_owned(),
            doubts => doubts.join("; "),
        };
        let input = format!(
            "Believed of it:\n{}\n\nDecides the purchase, and not known of it yet: {unsaid}\n\nAlready in doubt: \
             {doubts}\n\nThe ad, \"{}\":\n\n{}",
            known.join("\n"),
            finalist.title,
            finalist.text
        );

        let prompt = Prompt::new(
            Self::INSTRUCTIONS.to_owned(),
            judged,
            input,
            CheckedIn::schema(),
        );
        let answer = self
            .model
            .answer(&prompt)
            .await
            .map_err(|error| CheckerError::new(&error.to_string()))?;
        let checked = serde_json::from_str::<CheckedIn>(&answer).map_err(|error| {
            CheckerError::new(&format!("the model's answer is not the schema: {error}"))
        })?;

        Ok(checked.checked())
    }
}
