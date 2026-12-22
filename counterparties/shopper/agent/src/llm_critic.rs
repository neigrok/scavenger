use async_trait::async_trait;
use llm::{Llm, Prompt};
use shopper_actions::purchases::critic::{Critic, CriticError, Decision};
use shopper_domain::buying::dossier::{Dossier, Origin};
use shopper_domain::buying::omission::Omission;
use shopper_domain::buying::value::Variable;
use shopper_domain::buying::vocabulary::Said;

use crate::purchase_wire::OmissionsIn;

// a reader who has only what the person said, what decides the purchase and what it comes to for now, and never what its
// author had in mind
pub struct LlmCritic<'a> {
    model: &'a dyn Llm,
}

impl<'a> LlmCritic<'a> {
    const INSTRUCTIONS: &'static str = include_str!("critic.md");

    pub fn new(model: &'a dyn Llm) -> Self {
        Self { model }
    }
}

#[async_trait]
impl Critic for LlmCritic<'_> {
    async fn read(&self, decision: &Decision<'_>) -> Result<Vec<Omission>, CriticError> {
        let judged = decision.criteria.variables();
        let leading = decision.leading.iter().map(|dossier: &&Dossier| {
            let known = dossier.known().iter().filter(|(variable, known)| {
                judged.contains(variable)
                    || variable.as_str() == Variable::KIND
                    || matches!(known.origin(), Origin::Kind { .. })
            });
            let known = known.map(|(variable, known)| format!("{variable} {}", known.value()));

            format!("- {}", known.collect::<Vec<_>>().join(", "))
        });
        let leading = match leading.collect::<Vec<_>>().join("\n") {
            none if none.is_empty() => "nothing is found yet".to_owned(),
            leading => leading,
        };
        let sayable = decision.vocabulary.said().iter().map(Said::variable);
        let sayable = sayable.map(ToString::to_string).collect::<Vec<_>>().join(", ");

        let input = format!(
            "What they said:\n\n{}\n\nWhat decides the purchase:\n{}\n\nThe best offer of each kind that leads by it, the \
             first first:\n{leading}\n\nWhat offers say of themselves: {sayable}",
            decision.said,
            decision.criteria.words()
        );
        let prompt = Prompt::new(
            Self::INSTRUCTIONS.to_owned(),
            String::new(),
            input,
            OmissionsIn::schema(),
        );
        let answer = self
            .model
            .answer(&prompt)
            .await
            .map_err(|error| CriticError::new(&error.to_string()))?;
        let read = serde_json::from_str::<OmissionsIn>(&answer).map_err(|error| {
            CriticError::new(&format!("the model's answer is not the schema: {error}"))
        })?;

        Ok(read.omissions())
    }
}
