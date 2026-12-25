use async_trait::async_trait;
use serde::Deserialize;
use serde_json::Value;
use serde_json::value::RawValue;
use tokio::time::{Instant, timeout_at};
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

    // whether a person may speak next: the API refuses their message while a call waits for its answer, a server tool
    // for its result, or a system message for the model's reply
    pub fn takes_user_message(messages: &[Message]) -> bool {
        let replies = messages.iter().filter_map(|message| match message {
            Message::Model(reply) => Some(reply),
            Message::User(_)
            | Message::System(_)
            | Message::TurnSystem(_)
            | Message::Answers(_) => None,
        });
        let server_tools = replies
            .flat_map(|reply| reply.blocks())
            .filter_map(|block| match block {
                Block::Opaque(raw) => serde_json::from_str::<ServerToolBlock>(raw.get()).ok(),
                Block::Text(_) | Block::Call(_) => None,
            })
            .collect::<Vec<_>>();
        let is_answered =
            |id: &str| server_tools.iter().any(|block| block.tool_use_id.as_deref() == Some(id));
        let is_waiting = server_tools.iter().any(|block| {
            block.kind == "server_tool_use" && !block.id.as_deref().is_some_and(is_answered)
        });
        let is_unanswered = messages.windows(2).any(|pair| match (&pair[0], &pair[1]) {
            (Message::Model(reply), Message::Answers(_)) => reply.calls().is_empty(),
            (Message::Model(reply), _) => !reply.calls().is_empty(),
            (Message::System(_) | Message::TurnSystem(_), next) => {
                matches!(next, Message::User(_) | Message::Answers(_))
            }
            (Message::User(_) | Message::Answers(_), _) => false,
        });
        let is_replied = match messages.last() {
            None => true,
            Some(Message::Model(reply)) => reply.calls().is_empty(),
            Some(Message::User(_) | Message::Answers(_)) => true,
            Some(Message::System(_) | Message::TurnSystem(_)) => false,
        };

        is_replied && !is_unanswered && !is_waiting
    }
}

#[derive(Clone, Debug)]
pub enum Message {
    User(String),
    // what the app tells the model mid-conversation, past what is cached
    System(String),
    // a system message that renders for this turn only, until the next user message
    TurnSystem(String),
    Model(Reply),
    Answers(Vec<ToolAnswer>),
}

impl Message {
    // a call the harness wrote itself, with its answer, appended so the text reads as something read
    pub fn written_call(
        id: &str,
        name: &str,
        input: Box<RawValue>,
        outcome: ToolOutcome,
    ) -> (Message, Message) {
        let call = ToolCall::new(id, name, input);
        let reply = Reply::new(vec![Block::Call(call.clone())]);
        let answers = vec![ToolAnswer::new(&call, outcome)];

        (Message::Model(reply), Message::Answers(answers))
    }
}

#[derive(Clone, Debug)]
pub struct Reply {
    blocks: Vec<Block>,
    // the reply's content blocks as the API returned them, so they go back byte for byte
    raw: Option<Vec<Box<RawValue>>>,
    paused: bool,
}

impl Reply {
    pub fn new(blocks: Vec<Block>) -> Self {
        Self {
            blocks,
            raw: None,
            paused: false,
        }
    }

    pub fn read_content(content: Vec<Box<RawValue>>, paused: bool) -> Result<Self, LlmError> {
        let blocks = content
            .iter()
            .map(|block| {
                let kind: BlockKind = serde_json::from_str(block.get())?;

                match kind.kind.as_str() {
                    "text" => {
                        let text: TextBlock = serde_json::from_str(block.get())?;
                        Ok(Block::Text(text.text))
                    }
                    "tool_use" => {
                        let call: ToolUseBlock = serde_json::from_str(block.get())?;
                        Ok(Block::Call(ToolCall::new(&call.id, &call.name, call.input)))
                    }
                    _ => Ok(Block::Opaque(block.clone())),
                }
            })
            .collect::<Result<Vec<_>, serde_json::Error>>()
            .map_err(|error| LlmError::Unusable {
                reason: format!("a block of the reply does not read: {error}"),
            })?;

        Ok(Self {
            blocks,
            raw: Some(content),
            paused,
        })
    }

    // a reply as it was kept: one that ends in a server tool's call or result was paused, not ended
    pub fn restored(content: Vec<Box<RawValue>>) -> Result<Self, LlmError> {
        let reply = Self::read_content(content, false)?;
        let ends_in_server_tool = match reply.blocks.last() {
            Some(Block::Opaque(raw)) => {
                serde_json::from_str::<BlockKind>(raw.get()).is_ok_and(|block| {
                    block.kind == "server_tool_use" || block.kind.ends_with("_tool_result")
                })
            }
            Some(Block::Text(_) | Block::Call(_)) | None => false,
        };
        let paused = ends_in_server_tool && reply.calls().is_empty();

        Ok(Self { paused, ..reply })
    }

    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    pub fn raw_blocks(&self) -> Option<&[Box<RawValue>]> {
        self.raw.as_deref()
    }

    pub fn is_paused(&self) -> bool {
        self.paused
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

#[derive(Deserialize)]
struct BlockKind {
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct ServerToolBlock {
    #[serde(rename = "type")]
    kind: String,
    id: Option<String>,
    tool_use_id: Option<String>,
}

#[derive(Deserialize)]
struct TextBlock {
    text: String,
}

#[derive(Deserialize)]
struct ToolUseBlock {
    id: String,
    name: String,
    input: Box<RawValue>,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerTool {
    WebSearch { max_uses: u32 },
    WebFetch { max_uses: u32 },
}

impl ServerTool {
    pub fn web_search(max_uses: u32) -> Self {
        Self::WebSearch { max_uses }
    }

    pub fn web_fetch(max_uses: u32) -> Self {
        Self::WebFetch { max_uses }
    }

    pub fn name(&self) -> &'static str {
        match self {
            ServerTool::WebSearch { .. } => "web_search",
            ServerTool::WebFetch { .. } => "web_fetch",
        }
    }

    pub fn spec(&self) -> Value {
        match self {
            ServerTool::WebSearch { max_uses } => serde_json::json!({
                "type": "web_search_20260318",
                "name": "web_search",
                "max_uses": max_uses,
            }),
            ServerTool::WebFetch { max_uses } => serde_json::json!({
                "type": "web_fetch_20260318",
                "name": "web_fetch",
                "max_uses": max_uses,
                "citations": { "enabled": true },
            }),
        }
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
        server_tools: &[ServerTool],
        calls: Calls,
    ) -> Result<Reply, LlmError>;
}

// the tools the model is shown are the ones answered here, the same for the whole turn
#[async_trait]
pub trait Toolbox: Send + Sync {
    fn tools(&self) -> &[Tool];

    fn server_tools(&self) -> &[ServerTool];

    async fn answer(&self, call: &ToolCall) -> ToolOutcome;
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("a step of the turn can't be kept: {reason}")]
pub struct JournalError {
    reason: String,
}

impl JournalError {
    pub fn new(reason: &str) -> Self {
        Self {
            reason: reason.to_owned(),
        }
    }
}

// each reply and each set of answers is kept as it is made
#[async_trait]
pub trait Journal: Send + Sync {
    async fn keep(&self, message: &Message) -> Result<(), JournalError>;
}

pub struct NoJournal;

#[async_trait]
impl Journal for NoJournal {
    async fn keep(&self, _message: &Message) -> Result<(), JournalError> {
        Ok(())
    }
}

// once a turn has made its most calls, the model is asked to reply without tools: a turn ends in words. Every call the
// model made is kept with its answer however the turn ends, so its transcript can always be gone on with
pub struct Talk {
    talker: Box<dyn Talker>,
    most_calls: usize,
}

impl Talk {
    const MOST_PAUSES: usize = 16;

    pub fn new(talker: Box<dyn Talker>, most_calls: usize) -> Self {
        Self { talker, most_calls }
    }

    // a conversation cut off after a reply goes on from it: its calls are answered as not known to have run, and one
    // that called nothing is the turn's reply
    pub async fn turn(
        &self,
        mut conversation: Conversation,
        toolbox: &dyn Toolbox,
        journal: &dyn Journal,
        until: Instant,
    ) -> Turn {
        if let Some(Message::Model(reply)) = conversation.messages().last()
            && !reply.is_paused()
        {
            let reply = reply.clone();
            if reply.calls().is_empty() {
                return Turn::new(conversation, Ending::Replied(reply));
            }

            let answers = reply
                .calls()
                .into_iter()
                .map(|call| {
                    let unknown = "not known whether this ran: the turn was cut off by a restart. Check before \
                                   doing it again";
                    ToolAnswer::new(call, ToolOutcome::Failed(unknown.to_owned()))
                })
                .collect();
            let answered = Message::Answers(answers);
            if let Err(error) = journal.keep(&answered).await {
                return Turn::new(conversation, Ending::Unkept(error));
            }
            conversation = conversation.with_message(answered);
        }

        let mut calls_made = 0;
        let mut pauses = 0;

        let ending = loop {
            if Instant::now() >= until {
                break Ending::OutOfTime;
            }

            let calls = if calls_made < self.most_calls {
                Calls::Left
            } else {
                Calls::Spent
            };
            let replying = self.talker.reply(
                &conversation,
                toolbox.tools(),
                toolbox.server_tools(),
                calls,
            );
            let reply = match timeout_at(until, replying).await {
                Ok(Ok(reply)) => reply,
                Ok(Err(error)) => break Ending::Failed(error),
                Err(_) => break Ending::OutOfTime,
            };

            let has_calls = !reply.calls().is_empty();
            if !reply.is_paused() && !has_calls && reply.text().trim().is_empty() {
                break Ending::Silent;
            }

            let replied = Message::Model(reply.clone());
            if let Err(error) = journal.keep(&replied).await {
                break Ending::Unkept(error);
            }
            conversation = conversation.with_message(replied);

            if reply.is_paused() {
                pauses += 1;
                if pauses > Self::MOST_PAUSES {
                    break Ending::Failed(LlmError::Unusable {
                        reason: format!(
                            "the reply paused more than {} times without ending",
                            Self::MOST_PAUSES
                        ),
                    });
                }
                continue;
            }

            if !has_calls {
                break Ending::Replied(reply);
            }

            let mut answers = Vec::new();
            for call in reply.calls() {
                let outcome = if calls_made == self.most_calls {
                    ToolOutcome::Failed(
                        "not run: the turn has no tool calls left, reply with what you have"
                            .to_owned(),
                    )
                } else if Instant::now() >= until {
                    ToolOutcome::Failed("not run: the turn ran out of time".to_owned())
                } else {
                    calls_made += 1;
                    timeout_at(until, toolbox.answer(call)).await.unwrap_or_else(|_| {
                        ToolOutcome::Failed(
                            "not known whether this ran: the turn ran out of time. Check before doing it again"
                                .to_owned(),
                        )
                    })
                };
                answers.push(ToolAnswer::new(call, outcome));
            }

            let answered = Message::Answers(answers);
            if let Err(error) = journal.keep(&answered).await {
                break Ending::Unkept(error);
            }
            conversation = conversation.with_message(answered);

            if calls == Calls::Spent {
                break Ending::Failed(LlmError::Unusable {
                    reason: format!(
                        "the model called a tool after the turn's {} calls were spent",
                        self.most_calls
                    ),
                });
            }
            if calls_made == self.most_calls {
                warn!(
                    most_calls = self.most_calls,
                    "the turn spent its tool calls"
                );
            }
        };

        Turn::new(conversation, ending)
    }
}

#[derive(Debug)]
pub enum Ending {
    Replied(Reply),
    // a blank reply: the model said all it had to by its calls. The API doesn't take one back, so it is not kept
    Silent,
    Failed(LlmError),
    OutOfTime,
    Unkept(JournalError),
}

// the conversation with every reply and answer the turn kept, its last reply among them, however the turn ended
#[derive(Debug)]
pub struct Turn {
    conversation: Conversation,
    ending: Ending,
}

impl Turn {
    pub fn new(conversation: Conversation, ending: Ending) -> Self {
        Self {
            conversation,
            ending,
        }
    }

    pub fn conversation(&self) -> &Conversation {
        &self.conversation
    }

    pub fn ending(&self) -> &Ending {
        &self.ending
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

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
            _: &[ServerTool],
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

        fn server_tools(&self) -> &[ServerTool] {
            &[]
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
            Message::TurnSystem(text) => format!("turn system: {text}"),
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

    fn soon() -> Instant {
        Instant::now() + Duration::from_secs(60)
    }

    fn lines(turn: &Turn) -> Vec<String> {
        turn.conversation().messages().iter().map(line).collect()
    }

    fn ending(turn: &Turn) -> String {
        match turn.ending() {
            Ending::Replied(reply) => format!("replied: {}", reply.text()),
            Ending::Silent => "silent".to_owned(),
            Ending::Failed(error) => format!("failed: {error}"),
            Ending::OutOfTime => "out of time".to_owned(),
            Ending::Unkept(error) => format!("unkept: {error}"),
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

        let turn = talk.turn(conversation(), &prices, &NoJournal, soon()).await;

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

        let kept = lines(&turn);
        assert_eq!(kept[..5], asked[2].lines);
        assert_eq!(kept[5..], ["model: The blue sofa is 1,000 AED."]);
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

        let turn = talk.turn(conversation(), &prices, &NoJournal, soon()).await;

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
                reason: "claude-sonnet-5-6 answered 529".to_owned(),
            }),
        ];
        let (talk, _) = talk(replies, 5);
        let prices = prices();

        let turn = talk.turn(conversation(), &prices, &NoJournal, soon()).await;

        assert_eq!(
            lines(&turn)[1..],
            [
                r#"model: c1 price {"item":"Blue sofa"}"#,
                "answers: c1 1,000 AED"
            ]
        );
        assert_eq!(
            ending(&turn),
            "failed: the model could not be reached: claude-sonnet-5-6 answered 529"
        );
    }

    #[tokio::test]
    async fn a_blank_reply_ends_the_turn_in_silence_and_is_not_kept() {
        let thinking = RawValue::from_string(r#"{"type":"thinking","signature":"s1"}"#.to_owned());
        let replies = vec![
            Ok(Reply::new(vec![price_call("c1", "Blue sofa")])),
            Ok(Reply::new(vec![
                Block::Opaque(thinking.unwrap()),
                Block::Text(" ".to_owned()),
            ])),
        ];
        let (talk, _) = talk(replies, 5);

        let turn = talk.turn(conversation(), &prices(), &NoJournal, soon()).await;

        assert_eq!(ending(&turn), "silent");
        assert_eq!(
            lines(&turn)[1..],
            [
                r#"model: c1 price {"item":"Blue sofa"}"#,
                "answers: c1 1,000 AED"
            ]
        );
        assert!(Conversation::takes_user_message(
            turn.conversation().messages()
        ));
    }

    #[tokio::test]
    async fn a_paused_reply_goes_back_and_every_reply_and_answer_is_journaled_as_it_is_made() {
        struct RecordingJournal(Mutex<Vec<String>>);

        #[async_trait]
        impl Journal for RecordingJournal {
            async fn keep(&self, message: &Message) -> Result<(), JournalError> {
                self.0.lock().unwrap().push(line(message));
                Ok(())
            }
        }

        let paused_block =
            RawValue::from_string(r#"{"type":"web_search_tool_result","content":[]}"#.to_owned())
                .unwrap();
        let paused = Reply::read_content(vec![paused_block], true).unwrap();
        let replies = vec![
            Ok(paused),
            Ok(Reply::new(vec![price_call("c1", "Blue sofa")])),
            said("The blue sofa is 1,000 AED."),
        ];
        let (talk, _) = talk(replies, 5);
        let journal = RecordingJournal(Mutex::new(Vec::new()));

        let turn = talk.turn(conversation(), &prices(), &journal, soon()).await;

        assert_eq!(ending(&turn), "replied: The blue sofa is 1,000 AED.");
        assert_eq!(
            *journal.0.lock().unwrap(),
            [
                r#"model: {"type":"web_search_tool_result","content":[]}"#.to_owned(),
                r#"model: c1 price {"item":"Blue sofa"}"#.to_owned(),
                "answers: c1 1,000 AED".to_owned(),
                "model: The blue sofa is 1,000 AED.".to_owned(),
            ]
        );
    }

    #[tokio::test]
    async fn a_journal_that_cannot_keep_a_step_stops_the_turn_with_unkept() {
        struct BrokenJournal;

        #[async_trait]
        impl Journal for BrokenJournal {
            async fn keep(&self, _: &Message) -> Result<(), JournalError> {
                Err(JournalError::new("the disk is gone"))
            }
        }

        let (talk, _) = talk(vec![said("Hello.")], 5);

        let turn = talk.turn(conversation(), &prices(), &BrokenJournal, soon()).await;

        assert_eq!(
            ending(&turn),
            "unkept: a step of the turn can't be kept: the disk is gone"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_turn_out_of_time_in_a_tool_answers_every_call_so_its_transcript_can_go_on() {
        struct SlowShop(Vec<Tool>);

        #[async_trait]
        impl Toolbox for SlowShop {
            fn tools(&self) -> &[Tool] {
                &self.0
            }

            fn server_tools(&self) -> &[ServerTool] {
                &[]
            }

            async fn answer(&self, _: &ToolCall) -> ToolOutcome {
                std::future::pending().await
            }
        }

        let calls = Reply::new(vec![
            price_call("c1", "Blue sofa"),
            price_call("c2", "Red chair"),
        ]);
        let (talk, _) = talk(vec![Ok(calls)], 5);

        let turn = talk.turn(conversation(), &SlowShop(Vec::new()), &NoJournal, soon()).await;

        assert_eq!(ending(&turn), "out of time");
        assert_eq!(
            lines(&turn)[2],
            "answers: c1 failed: not known whether this ran: the turn ran out of time. Check before doing it again · \
             c2 failed: not run: the turn ran out of time"
        );
        let sorry = Message::Model(Reply::new(vec![Block::Text("Sorry.".to_owned())]));
        let closed = turn.conversation().clone().with_message(sorry);
        assert!(Conversation::takes_user_message(closed.messages()));
    }

    #[tokio::test]
    async fn a_conversation_cut_off_at_a_call_goes_on_with_it_answered_and_one_cut_off_at_a_reply_ends_with_it()
     {
        let cut = Message::Model(Reply::new(vec![price_call("c1", "Blue sofa")]));
        let (talk, _) = talk(vec![said("It is 1,000 AED.")], 5);

        let resumed = talk
            .turn(
                conversation().with_message(cut),
                &prices(),
                &NoJournal,
                soon(),
            )
            .await;
        let ended = talk
            .turn(
                resumed.conversation().clone(),
                &prices(),
                &NoJournal,
                soon(),
            )
            .await;

        assert_eq!(
            lines(&resumed)[1..],
            [
                r#"model: c1 price {"item":"Blue sofa"}"#,
                "answers: c1 failed: not known whether this ran: the turn was cut off by a restart. Check before doing \
                 it again",
                "model: It is 1,000 AED."
            ]
        );
        assert_eq!(lines(&ended), lines(&resumed));
        assert_eq!(ending(&ended), "replied: It is 1,000 AED.");
    }

    #[test]
    fn a_person_may_speak_only_after_a_reply_with_every_call_answered() {
        let raw = |json: &str| RawValue::from_string(json.to_owned()).unwrap();
        let user = || Message::User("A sofa".to_owned());
        let reply = || Message::Model(Reply::new(vec![Block::Text("Here.".to_owned())]));
        let searching =
            raw(r#"{"type":"server_tool_use","id":"s1","name":"web_search","input":{}}"#);
        let found = raw(r#"{"type":"web_search_tool_result","tool_use_id":"s1","content":[]}"#);
        let paused = Reply::restored(vec![searching]).unwrap();
        let finished =
            Reply::restored(vec![found, raw(r#"{"type":"text","text":"Found."}"#)]).unwrap();
        assert_eq!((paused.is_paused(), finished.is_paused()), (true, false));

        let takes = [
            vec![],
            vec![user(), reply()],
            vec![
                user(),
                Message::Model(paused.clone()),
                Message::Model(finished),
            ],
            vec![user()],
            vec![user(), Message::TurnSystem("It is noon.".to_owned())],
            vec![
                user(),
                Message::TurnSystem("It is noon.".to_owned()),
                user(),
                reply(),
            ],
            vec![
                user(),
                Message::Model(Reply::new(vec![price_call("c1", "Blue sofa")])),
                user(),
                reply(),
            ],
            vec![user(), Message::Model(paused), reply()],
        ]
        .iter()
        .map(|messages| Conversation::takes_user_message(messages))
        .collect::<Vec<_>>();

        assert_eq!(takes, [true, true, true, true, false, false, false, false]);
    }
}
