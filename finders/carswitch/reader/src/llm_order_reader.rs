use async_trait::async_trait;
use carswitch_actions::reader::{OrderReader, ReaderError};
use carswitch_domain::catalogue::Catalogue;
use carswitch_domain::reading::Reading;
use finder::broker::Order;
use llm::{Llm, LlmError, Prompt};

use crate::catalogue::reference;
use crate::instructions::INSTRUCTIONS;
use crate::schema::answer_schema;

pub struct LlmOrderReader<'a> {
    llm: &'a dyn Llm,
}

impl<'a> LlmOrderReader<'a> {
    pub fn new(llm: &'a dyn Llm) -> Self {
        Self { llm }
    }
}

#[async_trait]
impl OrderReader for LlmOrderReader<'_> {
    async fn read(&self, order: &Order, catalogue: &Catalogue) -> Result<Reading, ReaderError> {
        let prompt = Prompt::new(
            INSTRUCTIONS.to_owned(),
            reference(catalogue),
            order.content().to_owned(),
            answer_schema(catalogue),
        );

        let answered = self.llm.answer(&prompt).await.map_err(|error| match error {
            LlmError::Unavailable { reason } => ReaderError::Unavailable { reason },
            LlmError::Declined { explanation } => ReaderError::Declined {
                reason: explanation,
            },
            LlmError::Unusable { reason } => ReaderError::Unusable { reason },
        })?;

        crate::answer::parse(&answered)
    }
}
