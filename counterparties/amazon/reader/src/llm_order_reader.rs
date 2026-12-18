use amazon_actions::reader::{OrderReader, ReaderError};
use amazon_domain::reading::OrderReading;
use async_trait::async_trait;
use counterparty::taking::broker::Order;
use llm::remembering::{AnswerReader, ReadError, Remembering};
use llm::{LlmError, Prompt};

use crate::answered::Answered;

const INSTRUCTIONS: &str = include_str!("instructions.md");
const ORDER_CONTENT: &str = include_str!("../../../../docs/order-content.md");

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
    async fn read(&self, order: &Order) -> Result<OrderReading, ReaderError> {
        let prompt = Prompt::new(
            INSTRUCTIONS.to_owned(),
            ORDER_CONTENT.to_owned(),
            order.content().to_owned(),
            Answered::schema(),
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
    type Reading = OrderReading;
    type Error = ReaderError;

    fn read_answer(&self, answer: &str) -> Result<OrderReading, ReaderError> {
        let answered =
            serde_json::from_str::<Answered>(answer).map_err(|error| ReaderError::Unusable {
                reason: format!("the answer is not the schema: {error}"),
            })?;

        answered.into_reading()
    }
}
