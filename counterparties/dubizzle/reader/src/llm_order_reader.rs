use async_trait::async_trait;
use counterparty::taking::broker::Order;
use dubizzle_actions::reader::{OrderReader, ReaderError};
use dubizzle_domain::reading::OrderReading;
use dubizzle_domain::search::Emirate;
use llm::remembering::{AnswerReader, ReadError, Remembering};
use llm::{LlmError, Prompt};

use crate::answered::Answered;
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

#[cfg(test)]
mod tests {
    use counterparty::taking::broker::OrderId;
    use llm::PromptDigest;
    use llm::claude::{Claude, Config};
    use llm::remembering::{Memory, MemoryError};
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;

    struct NoMemory;

    #[async_trait]
    impl Memory for NoMemory {
        async fn recall(&self, _prompt: &PromptDigest) -> Result<Option<String>, MemoryError> {
            Ok(None)
        }

        async fn remember(&self, _prompt: &PromptDigest, _answer: &str) -> Result<(), MemoryError> {
            Ok(())
        }
    }

    #[tokio::test]
    #[ignore = "asks Claude itself: needs ANTHROPIC_API_KEY"]
    async fn the_live_model_filters_by_what_an_order_insists_on_and_nothing_it_only_prefers() {
        let key = std::env::var("ANTHROPIC_API_KEY").unwrap();
        let claude = Claude::new(Config::new(
            &key,
            "claude-opus-5-6",
            "claude-sonnet-5-6",
            "high",
            8000,
        ));
        let model = Remembering::new(Box::new(claude), Box::new(NoMemory));
        let reader = LlmOrderReader::new(&model);
        let read = async |content: &str| {
            let order = Order::new(
                OrderId::new(Uuid::from_u128(1)),
                content,
                None,
                datetime!(2026-01-01 10:00 UTC),
                datetime!(2026-01-02 10:00 UTC),
            );

            match reader.read(&order).await.unwrap() {
                OrderReading::Search { searches, caveats } => {
                    let described = searches.iter().map(|search| search.describe());

                    (described.collect::<Vec<_>>(), caveats.len())
                }
                OrderReading::Unservable { reason } => (vec![reason], 0),
            }
        };

        let typed = r#"{"answer":"items","want":"Toyota Corolla","category":"cars","location":"Dubai","constraints":[
            {"key":"year","op":"gte","value":2021},
            {"key":"mileage","op":"lte","value":90000},
            {"key":"specs","op":"eq","value":"gcc"},
            {"key":"transmission","op":"eq","value":"automatic"}]}"#;
        let preferring = r#"{"answer":"items","want":"Toyota Corolla","category":"cars","location":"Dubai","constraints":[
            {"key":"year","op":"gte","value":2021},
            {"key":"km","op":"lte","value":90000,"hard":false}]}"#;
        let spoken = r#"{"answer":"items","want":"a 2020 to 2022 hybrid Toyota Camry from its owner, no American import, ideally white"}"#;
        let market = r#"{"answer":"market","want":"Toyota Corolla","constraints":[{"key":"year","op":"gte","value":2021}]}"#;
        let furniture = r#"{"answer":"items","want":"corner sofa","location":"Dubai"}"#;

        assert_eq!(
            [
                read(typed).await,
                read(preferring).await,
                read(spoken).await,
                read(market).await,
                read(furniture).await,
            ],
            [
                (
                    vec![
                        "\"toyota corolla\" in Motors, from 2021, up to 90,000 km, GCC Specs, Automatic Transmission, in Dubai"
                            .to_owned()
                    ],
                    0
                ),
                (
                    vec!["\"toyota corolla\" in Motors, from 2021, in Dubai".to_owned()],
                    1
                ),
                (
                    vec![
                        "\"toyota camry\" in Motors, 2020 to 2022, GCC Specs or European Specs or Chinese Specs or \
                         Japanese Specs or Korean Specs or Canadian Specs or Other, Hybrid or Plug-in Hybrid, sold by \
                         Owner, anywhere in the UAE"
                            .to_owned()
                    ],
                    1
                ),
                (
                    vec!["\"toyota corolla\" in Motors, from 2021, anywhere in the UAE".to_owned()],
                    0
                ),
                (
                    vec!["\"corner sofa\" in Classifieds, in Dubai".to_owned()],
                    0
                ),
            ]
        );
    }
}
