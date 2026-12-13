use async_trait::async_trait;
use dubizzle_actions::reader::{OrderReader, ReaderError};
use dubizzle_domain::reading::OrderReading;
use dubizzle_domain::search::Emirate;
use finder::broker::Order;
use llm::{Llm, LlmError, Prompt};

use crate::answered::Answered;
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
    async fn read(&self, order: &Order) -> Result<OrderReading, ReaderError> {
        let emirates = Emirate::all()
            .map(|emirate| format!("- `{}`: {}", emirate.slug(), emirate.name()))
            .join("\n");
        let prompt = Prompt::new(
            INSTRUCTIONS.to_owned(),
            format!("The emirates:\n{emirates}"),
            order.content().to_owned(),
            answer_schema(),
        );

        let answered = self.llm.answer(&prompt).await.map_err(|error| match error {
            LlmError::Unavailable { reason } => ReaderError::Unavailable { reason },
            LlmError::Declined { explanation } => ReaderError::Declined {
                reason: explanation,
            },
            LlmError::Unusable { reason } => ReaderError::Unusable { reason },
        })?;

        let answered =
            serde_json::from_str::<Answered>(&answered).map_err(|error| ReaderError::Unusable {
                reason: format!("the answer is not the schema: {error}"),
            })?;

        answered.into_reading()
    }
}
