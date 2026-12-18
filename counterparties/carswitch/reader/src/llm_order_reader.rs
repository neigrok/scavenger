use async_trait::async_trait;
use carswitch_actions::reader::{OrderReader, ReaderError};
use carswitch_domain::catalogue::Catalogue;
use carswitch_domain::reading::Reading;
use counterparty::taking::broker::Order;
use llm::remembering::{AnswerReader, ReadError, Remembering};
use llm::{LlmError, Prompt};

use crate::catalogue::reference;
use crate::instructions::INSTRUCTIONS;
use crate::schema::answer_schema;

pub struct LlmOrderReader<'a> {
    model: &'a Remembering,
}

impl<'a> LlmOrderReader<'a> {
    pub fn new(model: &'a Remembering) -> Self {
        Self { model }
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

        self.model.read(&prompt, self).await.map_err(|error| match error {
            ReadError::Model(LlmError::Unavailable { reason }) => {
                ReaderError::Unavailable { reason }
            }
            ReadError::Model(LlmError::Declined { explanation }) => ReaderError::Declined {
                reason: explanation,
            },
            ReadError::Model(LlmError::Unusable { reason }) => ReaderError::Unusable { reason },
            ReadError::Answer(error) => error,
        })
    }
}

impl AnswerReader for LlmOrderReader<'_> {
    type Reading = Reading;
    type Error = ReaderError;

    fn read_answer(&self, answer: &str) -> Result<Reading, ReaderError> {
        crate::answer::parse(answer)
    }
}
