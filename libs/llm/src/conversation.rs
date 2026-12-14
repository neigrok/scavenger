use async_trait::async_trait;
use serde_json::Value;
use serde_json::value::RawValue;
use tracing::warn;

use crate::LlmError;

#[derive(Clone, Debug)]
pub struct Conversation {
    instructions: String,
    reference: String,
    messages: Vec<Message>,
}

impl Conversation {
    pub fn new(instructions: String, reference: String, messages: Vec<Message>) -> Self {
        Self {
            instructions,
            reference,
            messages,
        }
    }

    pub fn instructions(&self) -> &str {
        &self.instructions
    }

    pub fn reference(&self) -> &str {
        &self.reference
    }

    pub fn messages(&self) -> &[Message] {
        &self.messages
    }

    pub fn with_message(self, message: Message) -> Self {
        let mut messages = self.messages;
        messages.push(message);

        Self { messages, ..self }
    }
}

#[derive(Clone, Debug)]
pub enum Message {
    User(String),
    // what the app tells the model mid-conversation, past what is cached: how things stand this turn
    System(String),
    Model(Reply),
    Answers(Vec<ToolAnswer>),
}

#[derive(Clone, Debug)]
pub struct Reply {
    blocks: Vec<Block>,
}

impl Reply {
    pub fn new(blocks: Vec<Block>) -> Self {
        Self { blocks }
    }

    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    pub fn text(&self) -> String {
        self.blocks
            .iter()
            .filter_map(|block| match block {
                Block::Text(text) => Some(text.as_str()),
                Block::Call(_) | Block::Opaque(_) => None,
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    pub fn calls(&self) -> Vec<&ToolCall> {
        self.blocks
            .iter()
            .filter_map(|block| match block {
                Block::Call(call) => Some(call),
                Block::Text(_) | Block::Opaque(_) => None,
            })
            .collect()
    }
}

#[derive(Clone, Debug)]
pub enum Block {
    Text(String),
    Call(ToolCall),
    // the model's thinking, or any block of its own read nowhere here: it goes back as it came
    Opaque(Box<RawValue>),
}

// its input is kept as the model wrote it, so the model is shown back its own words
#[derive(Clone, Debug)]
pub struct ToolCall {
    id: String,
    name: String,
    input: Box<RawValue>,
}

impl ToolCall {
    pub fn new(id: &str, name: &str, input: Box<RawValue>) -> Self {
        Self {
            id: id.to_owned(),
            name: name.to_owned(),
            input,
        }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn input(&self) -> &RawValue {
        &self.input
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolOutcome {
    Done(String),
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolAnswer {
    call_id: String,
    outcome: ToolOutcome,
}

impl ToolAnswer {
    pub fn new(call: &ToolCall, outcome: ToolOutcome) -> Self {
        Self {
            call_id: call.id().to_owned(),
            outcome,
        }
    }

    pub fn call_id(&self) -> &str {
        &self.call_id
    }

    pub fn outcome(&self) -> &ToolOutcome {
        &self.outcome
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tool {
    name: String,
    description: String,
    input_schema: Value,
}

impl Tool {
    pub fn new(name: &str, description: &str, input_schema: Value) -> Self {
        Self {
            name: name.to_owned(),
            description: description.to_owned(),
            input_schema,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn description(&self) -> &str {
        &self.description
    }

    pub fn input_schema(&self) -> &Value {
        &self.input_schema
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Calls {
    Left,
    Spent,
}

#[async_trait]
pub trait Talker: Send + Sync {
    async fn reply(
        &self,
        conversation: &Conversation,
        tools: &[Tool],
        calls: Calls,
    ) -> Result<Reply, LlmError>;
}

// the tools the model is shown are the ones answered here, the same for the whole turn
#[async_trait]
pub trait Toolbox: Send + Sync {
    fn tools(&self) -> &[Tool];

    async fn answer(&self, call: &ToolCall) -> ToolOutcome;
}

// once a turn has made its most calls, the model is asked to reply without tools: a turn ends in words
pub struct Talk {
    talker: Box<dyn Talker>,
    most_calls: usize,
}

impl Talk {
    pub fn new(talker: Box<dyn Talker>, most_calls: usize) -> Self {
        Self { talker, most_calls }
    }

    pub async fn turn(&self, mut conversation: Conversation, toolbox: &dyn Toolbox) -> Turn {
        let start = conversation.messages().len();
        let mut calls_made = 0;

        let ending = loop {
            let calls = if calls_made < self.most_calls {
                Calls::Left
            } else {
                Calls::Spent
            };
            let reply = match self.talker.reply(&conversation, toolbox.tools(), calls).await {
                Ok(reply) => reply,
                Err(error) => break Ending::Failed(error),
            };

            if reply.calls().is_empty() && reply.text().is_empty() {
                break Ending::Failed(LlmError::Unusable {
                    reason: "the model ended its turn without a word".to_owned(),
                });
            }

            if reply.calls().is_empty() {
                break Ending::Replied(reply);
            }

            if calls == Calls::Spent {
                break Ending::Failed(LlmError::Unusable {
                    reason: format!(
                        "the model called a tool after the turn's {} calls were spent",
                        self.most_calls
                    ),
                });
            }

            let mut answers = Vec::new();
            for call in reply.calls() {
                if calls_made == self.most_calls {
                    let refused = ToolOutcome::Failed(
                        "not run: the turn has no tool calls left, reply with what you have"
                            .to_owned(),
                    );
                    answers.push(ToolAnswer::new(call, refused));
                    continue;
                }

                calls_made += 1;
                let outcome = toolbox.answer(call).await;
                answers.push(ToolAnswer::new(call, outcome));
            }

            if calls_made == self.most_calls {
                warn!(
                    most_calls = self.most_calls,
                    "the turn spent its tool calls"
                );
            }

            conversation = conversation
                .with_message(Message::Model(reply))
                .with_message(Message::Answers(answers));
        };

        Turn::new(conversation.messages()[start..].to_vec(), ending)
    }
}

#[derive(Debug)]
pub enum Ending {
    Replied(Reply),
    Failed(LlmError),
}

// the model's replies that called tools and their answers, in order, kept however the turn ended
#[derive(Debug)]
pub struct Turn {
    steps: Vec<Message>,
    ending: Ending,
}

impl Turn {
    pub fn new(steps: Vec<Message>, ending: Ending) -> Self {
        Self { steps, ending }
    }

    pub fn steps(&self) -> &[Message] {
        &self.steps
    }

    pub fn ending(&self) -> &Ending {
        &self.ending
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    use serde_json::json;

    use super::*;

    struct Scripted {
        replies: Mutex<VecDeque<Result<Reply, LlmError>>>,
        asked: Arc<Mutex<Vec<Asked>>>,
    }

    struct Asked {
        calls: Calls,
        tools: Vec<String>,
        lines: Vec<String>,
    }

    #[async_trait]
    impl Talker for Scripted {
        async fn reply(
            &self,
            conversation: &Conversation,
            tools: &[Tool],
            calls: Calls,
        ) -> Result<Reply, LlmError> {
            self.asked.lock().unwrap().push(Asked {
                calls,
                tools: tools.iter().map(|tool| tool.name().to_owned()).collect(),
                lines: conversation.messages().iter().map(line).collect(),
            });

            self.replies.lock().unwrap().pop_front().unwrap()
        }
    }

    struct Prices {
        tools: Vec<Tool>,
        asked: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl Toolbox for Prices {
        fn tools(&self) -> &[Tool] {
            &self.tools
        }

        async fn answer(&self, call: &ToolCall) -> ToolOutcome {
            self.asked.lock().unwrap().push(call.input().get().to_owned());

            match call.input().get() {
                r#"{"item":"Blue sofa"}"# => ToolOutcome::Done("1,000 AED".to_owned()),
                other => ToolOutcome::Failed(format!("no price for {other}")),
            }
        }
    }

    fn prices() -> Prices {
        Prices {
            tools: vec![Tool::new(
                "price",
                "an item's price",
                json!({ "type": "object" }),
            )],
            asked: Mutex::new(Vec::new()),
        }
    }

    fn talk(
        replies: Vec<Result<Reply, LlmError>>,
        most_calls: usize,
    ) -> (Talk, Arc<Mutex<Vec<Asked>>>) {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let scripted = Scripted {
            replies: Mutex::new(replies.into()),
            asked: Arc::clone(&asked),
        };

        (Talk::new(Box::new(scripted), most_calls), asked)
    }

    fn conversation() -> Conversation {
        Conversation::new(
            "You price furniture.".to_owned(),
            "Prices are in AED.".to_owned(),
            vec![Message::User(
                "What do the blue sofa and the red chair cost?".to_owned(),
            )],
        )
    }

    fn price_call(id: &str, item: &str) -> Block {
        let input = RawValue::from_string(json!({ "item": item }).to_string()).unwrap();

        Block::Call(ToolCall::new(id, "price", input))
    }

    fn said(text: &str) -> Result<Reply, LlmError> {
        Ok(Reply::new(vec![Block::Text(text.to_owned())]))
    }

    fn line(message: &Message) -> String {
        match message {
            Message::User(text) => format!("user: {text}"),
            Message::System(text) => format!("system: {text}"),
            Message::Model(reply) => {
                let blocks = reply
                    .blocks()
                    .iter()
                    .map(|block| match block {
                        Block::Text(text) => text.clone(),
                        Block::Call(call) => {
                            format!("{} {} {}", call.id(), call.name(), call.input().get())
                        }
                        Block::Opaque(raw) => raw.get().to_owned(),
                    })
                    .collect::<Vec<_>>();

                format!("model: {}", blocks.join(" · "))
            }
            Message::Answers(answers) => {
                let outcomes = answers
                    .iter()
                    .map(|answer| match answer.outcome() {
                        ToolOutcome::Done(text) => format!("{} {text}", answer.call_id()),
                        ToolOutcome::Failed(reason) => {
                            format!("{} failed: {reason}", answer.call_id())
                        }
                    })
                    .collect::<Vec<_>>();

                format!("answers: {}", outcomes.join(" · "))
            }
        }
    }

    fn ending(turn: &Turn) -> String {
        match turn.ending() {
            Ending::Replied(reply) => format!("replied: {}", reply.text()),
            Ending::Failed(error) => format!("failed: {error}"),
        }
    }

    #[tokio::test]
    async fn a_turn_answers_each_call_and_ends_with_the_reply_that_calls_none() {
        let thinking = RawValue::from_string(r#"{"type":"thinking","signature":"s1"}"#.to_owned());
        let replies = vec![
            Ok(Reply::new(vec![
                Block::Text("Looking.".to_owned()),
                price_call("c1", "Blue sofa"),
            ])),
            Ok(Reply::new(vec![
                Block::Opaque(thinking.unwrap()),
                price_call("c2", "Red chair"),
            ])),
            said("The blue sofa is 1,000 AED."),
        ];
        let (talk, asked) = talk(replies, 5);
        let prices = prices();

        let turn = talk.turn(conversation(), &prices).await;

        assert_eq!(
            *prices.asked.lock().unwrap(),
            [r#"{"item":"Blue sofa"}"#, r#"{"item":"Red chair"}"#]
        );

        let asked = asked.lock().unwrap();
        let calls = asked.iter().map(|asked| asked.calls).collect::<Vec<_>>();
        assert_eq!(calls, [Calls::Left, Calls::Left, Calls::Left]);
        assert_eq!(asked[0].tools, ["price"]);
        assert_eq!(
            asked[2].lines,
            [
                "user: What do the blue sofa and the red chair cost?",
                r#"model: Looking. · c1 price {"item":"Blue sofa"}"#,
                "answers: c1 1,000 AED",
                r#"model: {"type":"thinking","signature":"s1"} · c2 price {"item":"Red chair"}"#,
                r#"answers: c2 failed: no price for {"item":"Red chair"}"#,
            ]
        );

        assert_eq!(
            turn.steps().iter().map(line).collect::<Vec<_>>(),
            asked[2].lines[1..]
        );
        assert_eq!(ending(&turn), "replied: The blue sofa is 1,000 AED.");
    }

    #[tokio::test]
    async fn calls_past_the_turns_most_are_not_run_and_the_model_replies_without_tools() {
        let replies = vec![
            Ok(Reply::new(vec![
                price_call("c1", "Blue sofa"),
                price_call("c2", "Red chair"),
            ])),
            said("The blue sofa is 1,000 AED."),
        ];
        let (talk, asked) = talk(replies, 1);
        let prices = prices();

        let turn = talk.turn(conversation(), &prices).await;

        assert_eq!(*prices.asked.lock().unwrap(), [r#"{"item":"Blue sofa"}"#]);

        let asked = asked.lock().unwrap();
        let calls = asked.iter().map(|asked| asked.calls).collect::<Vec<_>>();
        assert_eq!(calls, [Calls::Left, Calls::Spent]);
        assert_eq!(
            asked[1].lines,
            [
                "user: What do the blue sofa and the red chair cost?",
                r#"model: c1 price {"item":"Blue sofa"} · c2 price {"item":"Red chair"}"#,
                "answers: c1 1,000 AED · c2 failed: not run: the turn has no tool calls left, reply with what you have",
            ]
        );

        assert_eq!(ending(&turn), "replied: The blue sofa is 1,000 AED.");
    }

    #[tokio::test]
    async fn a_turn_the_model_fails_keeps_the_calls_it_made() {
        let replies = vec![
            Ok(Reply::new(vec![price_call("c1", "Blue sofa")])),
            Err(LlmError::Unavailable {
                reason: "claude-sonnet-5-5 answered 529".to_owned(),
            }),
        ];
        let (talk, _) = talk(replies, 5);
        let prices = prices();

        let turn = talk.turn(conversation(), &prices).await;

        assert_eq!(
            turn.steps().iter().map(line).collect::<Vec<_>>(),
            [
                r#"model: c1 price {"item":"Blue sofa"}"#,
                "answers: c1 1,000 AED"
            ]
        );
        assert_eq!(
            ending(&turn),
            "failed: the model could not be reached: claude-sonnet-5-5 answered 529"
        );
    }

    #[tokio::test]
    async fn a_reply_with_neither_words_nor_calls_fails_the_turn() {
        let thinking = RawValue::from_string(r#"{"type":"thinking","signature":"s1"}"#.to_owned());
        let (talk, _) = talk(
            vec![Ok(Reply::new(vec![Block::Opaque(thinking.unwrap())]))],
            5,
        );

        let turn = talk.turn(conversation(), &prices()).await;

        assert_eq!(
            ending(&turn),
            "failed: the model's answer is unusable: the model ended its turn without a word"
        );
    }
}
