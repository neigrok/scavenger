use std::collections::BTreeSet;
use std::io::BufReader;
use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use serde_json::{Value, json};
use tokio::sync::Semaphore;
use tracing::{Span, info, warn};

use crate::conversation::{
    Block, Calls, Conversation, Message, Reply, ServerTool, Talker, Tool, ToolAnswer, ToolOutcome,
};
use crate::streamed_reply::{StreamError, StreamedReply};
use crate::web::{WebAnswer, WebLlm};
use crate::{Llm, LlmError, Prompt};

const MESSAGES: &str = "https://api.anthropic.com/v1/messages";
const VERSION: &str = "2023-06-01";
const FALLBACKS: &str = "server-side-fallback-2026-07-01";
const CLEAR_AT: &str = "mid-conversation-system-clear-at-2026-08-21";
const TRIES: u32 = 3;
// the account takes only so many calls at once from all its services together, and a bot may be given twenty orders in a
// second: each bot has a few of its prompts answered at a time, and the rest wait their turn
const ANSWERS_AT_ONCE: usize = 6;
const OFF_SCHEMA: &str = "schema_enforcement_failed";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    key: String,
    model: String,
    fallback: String,
    effort: String,
    tokens: u32,
}

impl Config {
    pub fn new(key: &str, model: &str, fallback: &str, effort: &str, tokens: u32) -> Self {
        Self {
            key: key.to_owned(),
            model: model.to_owned(),
            fallback: fallback.to_owned(),
            effort: effort.to_owned(),
            tokens,
        }
    }

    pub fn model(&self) -> &str {
        &self.model
    }
}

pub struct Claude {
    config: Config,
    answers: Semaphore,
}

impl Claude {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            answers: Semaphore::new(ANSWERS_AT_ONCE),
        }
    }

    pub fn model_and_effort(&self) -> String {
        format!("{} at {} effort", self.config.model, self.config.effort)
    }

    // an overload, a rate limit or a lost connection is asked again; the API's refusal of a request is not. The reply
    // streams, so an answer that runs away is given up as soon as it shows
    fn post(&self, model: &str, betas: &[&str], body: &impl Serialize) -> Result<String, LlmError> {
        // a stalled connection is given up, so it can't hold its thread for good
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(600)))
            .build()
            .new_agent();

        for tried in 1..=TRIES {
            let mut request = agent
                .post(MESSAGES)
                .header("x-api-key", &self.config.key)
                .header("anthropic-version", VERSION);
            if !betas.is_empty() {
                request = request.header("anthropic-beta", betas.join(","));
            }

            let (reason, retry_after) = match request.send_json(body) {
                Err(error) => (format!("{model} gave no answer: {error}"), None),
                Ok(mut response) if response.status().as_u16() < 400 => {
                    let mut events = BufReader::new(response.body_mut().as_reader());

                    match StreamedReply::read(&mut events) {
                        Ok(message) => return Ok(message),
                        Err(StreamError::BrokenOff { reason }) => {
                            (format!("{model} broke off: {reason}"), None)
                        }
                        Err(
                            error @ (StreamError::RanAway { .. } | StreamError::Unreadable { .. }),
                        ) => {
                            return Err(LlmError::Unusable {
                                reason: error.to_string(),
                            });
                        }
                    }
                }
                Ok(mut response) => {
                    let status = response.status().as_u16();
                    let retry_after = response
                        .headers()
                        .get("retry-after")
                        .and_then(|value| value.to_str().ok())
                        .and_then(|value| value.parse::<u64>().ok());
                    let text = response.body_mut().read_to_string().map_err(|error| {
                        LlmError::Unavailable {
                            reason: format!("{model}'s answer could not be read: {error}"),
                        }
                    })?;

                    let reason = format!("{model} answered {status}: {text}");
                    if !(status == 408 || status == 429 || status >= 500) {
                        return Err(LlmError::Unavailable { reason });
                    }

                    (reason, retry_after)
                }
            };

            if tried == TRIES {
                return Err(LlmError::Unavailable {
                    reason: format!("{reason} (asked {TRIES} times)"),
                });
            }

            let wait = Duration::from_secs(retry_after.unwrap_or(2_u64.pow(tried)).min(60));
            info!(%reason, ?wait, "the model is asked again");
            std::thread::sleep(wait);
        }

        unreachable!("the last try returns")
    }

    // asks the model, and the fallback when the model declines
    async fn ask(&self, prompt: &Prompt, tools: Vec<Value>) -> Result<Reply, LlmError> {
        let config = self.config.clone();
        let prompt = prompt.clone();
        let span = Span::current();

        tokio::task::spawn_blocking(move || {
            let _entered = span.entered();
            let claude = Claude::new(config);
            let ask = |model: &str| {
                let body = PromptOut::new(&prompt, &tools, &claude.config, model);
                let answered = claude.post(model, &[], &body)?;
                if !is_off_schema(&answered) {
                    return read_reply(&answered);
                }

                warn!(
                    model,
                    "the answer never fit its schema, and is asked for again"
                );
                read_reply(&claude.post(model, &[], &body)?)
            };

            match ask(&claude.config.model) {
                Err(LlmError::Declined { .. }) => ask(&claude.config.fallback),
                other => other,
            }
        })
        .await
        .map_err(|error| LlmError::Unavailable {
            reason: error.to_string(),
        })?
    }
}

#[async_trait]
impl Llm for Claude {
    async fn answer(&self, prompt: &Prompt) -> Result<String, LlmError> {
        let _turn = self.answers.acquire().await.map_err(|error| LlmError::Unavailable {
            reason: error.to_string(),
        })?;
        let reply = self.ask(prompt, Vec::new()).await?;

        read_answer(&reply)
    }
}

#[async_trait]
impl WebLlm for Claude {
    async fn answer_from_web(
        &self,
        prompt: &Prompt,
        most_searches: usize,
    ) -> Result<WebAnswer, LlmError> {
        let web_search = json!({
            "type": "web_search_20250305",
            "name": "web_search",
            "max_uses": most_searches,
        });
        let reply = self.ask(prompt, vec![web_search]).await?;
        let pages = read_pages(&reply)?;

        Ok(WebAnswer::new(&read_answer(&reply)?, pages))
    }
}

// a refused reply is asked again by the API of a model it picks, and the turn's later calls stay on that model
#[async_trait]
impl Talker for Claude {
    async fn reply(
        &self,
        conversation: &Conversation,
        tools: &[Tool],
        server_tools: &[ServerTool],
        calls: Calls,
    ) -> Result<Reply, LlmError> {
        let config = self.config.clone();
        let conversation = conversation.clone();
        let tools = tools.to_vec();
        let server_tools = server_tools.to_vec();
        let span = Span::current();

        tokio::task::spawn_blocking(move || {
            let _entered = span.entered();
            let claude = Claude::new(config);
            let model = &claude.config.model;
            let body = ConversationOut::new(
                &conversation,
                &tools,
                &server_tools,
                calls,
                &claude.config,
                model,
            );
            let clear_at = conversation
                .messages()
                .iter()
                .any(|message| matches!(message, Message::TurnSystem(_)));
            let answered = match clear_at {
                true => claude.post(model, &[FALLBACKS, CLEAR_AT], &body)?,
                false => claude.post(model, &[FALLBACKS], &body)?,
            };

            read_reply(&answered)
        })
        .await
        .map_err(|error| LlmError::Unavailable {
            reason: error.to_string(),
        })?
    }
}

pub fn read_answer(reply: &Reply) -> Result<String, LlmError> {
    let text = reply
        .blocks()
        .iter()
        .filter_map(|block| match block {
            Block::Text(text) => Some(text.as_str()),
            Block::Call(_) | Block::Opaque(_) => None,
        })
        .collect::<String>();

    if text.is_empty() {
        return Err(LlmError::Unusable {
            reason: "no text in the answer".to_owned(),
        });
    }

    Ok(text)
}

// the pages a reply's searches brought. An answer with no search behind it, or with none that worked, has nothing to
// answer from, which isn't the same as having found nothing
pub fn read_pages(reply: &Reply) -> Result<BTreeSet<String>, LlmError> {
    let mut pages = BTreeSet::new();
    let mut brought = false;
    let mut failure = None;

    for block in reply.blocks() {
        let Block::Opaque(block) = block else {
            continue;
        };
        // a block of another kind has no search results in it
        let Ok(WebBlockIn::WebSearchToolResult { content }) = serde_json::from_str(block.get())
        else {
            continue;
        };

        match content {
            SearchedIn::Pages(found) => {
                brought = true;
                pages.extend(found.into_iter().map(|page| page.url));
            }
            SearchedIn::Failed { error_code } => failure = Some(error_code),
        }
    }

    if brought {
        return Ok(pages);
    }

    match failure {
        Some(failure) => Err(LlmError::Unavailable {
            reason: format!("no web search worked: {failure}"),
        }),
        None => Err(LlmError::Unusable {
            reason: "it answered without searching the web".to_owned(),
        }),
    }
}

// the addresses a reply's server tools brought: search results and fetched pages, as well as cited sources
pub fn read_addresses(reply: &Reply) -> BTreeSet<String> {
    let mut addresses = BTreeSet::new();

    if let Some(raw_blocks) = reply.raw_blocks() {
        for raw in raw_blocks {
            let Ok(block) = serde_json::from_str::<Value>(raw.get()) else {
                continue;
            };

            collect_addresses(&block, &mut addresses);
        }
    } else {
        for block in reply.blocks() {
            if let Block::Opaque(raw) = block
                && let Ok(block) = serde_json::from_str::<Value>(raw.get())
            {
                collect_addresses(&block, &mut addresses);
            }
        }
    }

    addresses
}

fn collect_addresses(block: &Value, addresses: &mut BTreeSet<String>) {
    match block.get("type").and_then(Value::as_str) {
        Some("web_search_tool_result") => {
            if let Some(results) = block.get("content").and_then(Value::as_array) {
                for result in results {
                    if let Some(url) = result.get("url").and_then(Value::as_str) {
                        addresses.insert(url.to_owned());
                    }
                }
            }
        }
        Some("web_fetch_tool_result") => {
            if let Some(url) =
                block.get("content").and_then(|content| content.get("url")).and_then(Value::as_str)
            {
                addresses.insert(url.to_owned());
            }
        }
        _ => {}
    }

    if let Some(citations) = block.get("citations").and_then(Value::as_array) {
        for citation in citations {
            if let Some(url) = citation.get("url").and_then(Value::as_str) {
                addresses.insert(url.to_owned());
            }
        }
    }
}

// whether the model gave up on fitting its answer to the schema: nothing of such a reply is to be read
fn is_off_schema(answered: &str) -> bool {
    serde_json::from_str::<ReplyIn>(answered)
        .is_ok_and(|replied| replied.stop_reason.as_deref() == Some(OFF_SCHEMA))
}

// a refused or cut reply runs none of its calls: a call cut short may be missing the end of its input
pub fn read_reply(answered: &str) -> Result<Reply, LlmError> {
    let replied: ReplyIn = serde_json::from_str(answered).map_err(|error| LlmError::Unusable {
        reason: format!("the reply does not read: {error}"),
    })?;

    // what each reply took, so a cut or an odd one can be told apart afterwards
    if let Some(usage) = &replied.usage {
        info!(
            model = replied.model.as_deref().unwrap_or("unnamed"),
            stop = replied.stop_reason.as_deref().unwrap_or("none"),
            input = usage.input_tokens,
            cached = usage.cache_read_input_tokens,
            written = usage.cache_creation_input_tokens,
            output = usage.output_tokens,
            searched = usage.server_tool_use.web_search_requests,
            "the model replied"
        );
    }

    match replied.stop_reason.as_deref() {
        Some("end_turn" | "tool_use" | "stop_sequence") => {}
        Some("refusal") => {
            return Err(LlmError::Declined {
                explanation: replied.stop_details.map_or_else(
                    || "no details given".to_owned(),
                    |details| details.get().to_owned(),
                ),
            });
        }
        // how far its answer got tells thinking that ran on from an answer that did
        Some(cut @ ("max_tokens" | "model_context_window_exceeded")) => {
            let last = replied.content.last();
            let last = last.and_then(|block| serde_json::from_str::<CallIn>(block.get()).ok());
            if let Some(CallIn::ToolUse { name } | CallIn::ServerToolUse { name }) = last {
                return Err(LlmError::Unusable {
                    reason: format!(
                        "the reply was cut short at {cut} in the middle of a call to {name}"
                    ),
                });
            }

            let answer = replied
                .content
                .iter()
                .filter(|block| {
                    serde_json::from_str::<KindIn>(block.get())
                        .is_ok_and(|kind| kind.kind == "text")
                })
                .filter_map(|block| serde_json::from_str::<TextIn>(block.get()).ok())
                .map(|text| text.text)
                .collect::<String>();
            let written = answer.chars().count();
            let blank = answer.chars().filter(|letter| letter.is_whitespace()).count();

            if written == 0 {
                return Err(LlmError::Unusable {
                    reason: format!(
                        "the reply was cut short at {cut} while thinking, before its answer began"
                    ),
                });
            }

            return Err(LlmError::Unusable {
                reason: format!(
                    "the reply was cut short at {cut} with {written} characters of its answer written, {blank} of \
                     them blank"
                ),
            });
        }
        Some("pause_turn") => {}
        Some(OFF_SCHEMA) => {
            return Err(LlmError::Unusable {
                reason: "the answer never fit the schema it was asked for in".to_owned(),
            });
        }
        Some(other) => {
            return Err(LlmError::Unusable {
                reason: format!("the reply stopped at {other}, which is not read here"),
            });
        }
        None => {
            return Err(LlmError::Unusable {
                reason: "the reply has no stop reason".to_owned(),
            });
        }
    }

    let paused = replied.stop_reason.as_deref() == Some("pause_turn");

    Reply::read_content(replied.content, paused)
}

#[derive(Deserialize)]
struct ReplyIn {
    model: Option<String>,
    stop_reason: Option<String>,
    stop_details: Option<Box<RawValue>>,
    usage: Option<UsageIn>,
    content: Vec<Box<RawValue>>,
}

#[derive(Deserialize)]
struct UsageIn {
    input_tokens: u64,
    output_tokens: u64,
    #[serde(default)]
    cache_read_input_tokens: u64,
    #[serde(default)]
    cache_creation_input_tokens: u64,
    #[serde(default)]
    server_tool_use: ServerToolUsageIn,
}

#[derive(Deserialize, Default)]
struct ServerToolUsageIn {
    #[serde(default)]
    web_search_requests: u64,
}

#[derive(Deserialize)]
struct KindIn {
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct TextIn {
    text: String,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum CallIn {
    ToolUse { name: String },
    ServerToolUse { name: String },
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum WebBlockIn {
    WebSearchToolResult { content: SearchedIn },
}

#[derive(Deserialize)]
#[serde(untagged)]
enum SearchedIn {
    Pages(Vec<WebPageIn>),
    Failed { error_code: String },
}

#[derive(Deserialize)]
struct WebPageIn {
    url: String,
}

#[derive(Serialize)]
struct PromptOut<'a> {
    model: &'a str,
    max_tokens: u32,
    stream: bool,
    output_config: Value,
    #[serde(skip_serializing_if = "<[Value]>::is_empty")]
    tools: &'a [Value],
    system: Value,
    messages: Vec<MessageOut<'a>>,
}

impl<'a> PromptOut<'a> {
    fn new(prompt: &'a Prompt, tools: &'a [Value], config: &Config, model: &'a str) -> Self {
        // a mark caches what goes before it too, and a block without text can't carry one: without a reference, the
        // instructions are what is cached
        let system = match prompt.reference().is_empty() {
            true => json!([{
                "type": "text",
                "text": prompt.instructions(),
                "cache_control": { "type": "ephemeral" },
            }]),
            false => json!([
                { "type": "text", "text": prompt.instructions() },
                {
                    "type": "text",
                    "text": prompt.reference(),
                    "cache_control": { "type": "ephemeral" },
                },
            ]),
        };

        Self {
            model,
            max_tokens: config.tokens,
            stream: true,
            tools,
            output_config: json!({
                "effort": config.effort,
                "format": { "type": "json_schema", "schema": prompt.answer_schema() },
            }),
            system,
            messages: vec![MessageOut {
                role: "user",
                clear_at: None,
                content: vec![BlockOut::Text {
                    text: prompt.input(),
                }],
            }],
        }
    }
}

// tools go before the instructions, so the instructions' mark caches both; the request's own marks the talk so far
#[derive(Serialize)]
struct ConversationOut<'a> {
    model: &'a str,
    max_tokens: u32,
    stream: bool,
    output_config: Value,
    fallbacks: &'static str,
    cache_control: Value,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_choice: Option<Value>,
    system: Value,
    messages: Vec<MessageOut<'a>>,
}

impl<'a> ConversationOut<'a> {
    fn new(
        conversation: &'a Conversation,
        tools: &[Tool],
        server_tools: &[ServerTool],
        calls: Calls,
        config: &Config,
        model: &'a str,
    ) -> Self {
        // a block without text can't carry a mark: a conversation without a reference has none
        let instructions = json!({
            "type": "text",
            "text": conversation.instructions(),
            "cache_control": { "type": "ephemeral" },
        });
        let system = match conversation.reference().is_empty() {
            true => json!([instructions]),
            false => json!([
                instructions,
                {
                    "type": "text",
                    "text": conversation.reference(),
                    "cache_control": { "type": "ephemeral" },
                },
            ]),
        };

        let tool_choice = match (tools.is_empty(), calls) {
            (true, Calls::Left | Calls::Spent) => None,
            (false, Calls::Left) => Some(json!({ "type": "auto" })),
            (false, Calls::Spent) => Some(json!({ "type": "none" })),
        };

        Self {
            model,
            max_tokens: config.tokens,
            stream: true,
            output_config: json!({ "effort": config.effort }),
            fallbacks: "default",
            cache_control: json!({ "type": "ephemeral" }),
            tools: tools
                .iter()
                .map(|tool| {
                    json!({
                        "name": tool.name(),
                        "description": tool.description(),
                        "input_schema": tool.input_schema(),
                    })
                })
                .chain(server_tools.iter().map(ServerTool::spec))
                .collect(),
            tool_choice,
            system,
            messages: conversation.messages().iter().map(MessageOut::from).collect(),
        }
    }
}

// typed, not built as a Value, which sorts an object's keys: what the model wrote goes back byte for byte
#[derive(Serialize)]
struct MessageOut<'a> {
    role: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    clear_at: Option<&'static str>,
    content: Vec<BlockOut<'a>>,
}

impl<'a> From<&'a Message> for MessageOut<'a> {
    fn from(message: &'a Message) -> Self {
        match message {
            Message::User(text) => Self {
                role: "user",
                clear_at: None,
                content: vec![BlockOut::Text { text }],
            },
            Message::System(text) => Self {
                role: "system",
                clear_at: None,
                content: vec![BlockOut::Text { text }],
            },
            Message::TurnSystem(text) => Self {
                role: "system",
                clear_at: Some("next_user_message"),
                content: vec![BlockOut::Text { text }],
            },
            Message::Model(reply) => Self {
                role: "assistant",
                clear_at: None,
                content: match reply.raw_blocks() {
                    Some(blocks) => blocks.iter().map(|block| BlockOut::Opaque(block)).collect(),
                    None => reply.blocks().iter().map(BlockOut::from).collect(),
                },
            },
            Message::Answers(answers) => Self {
                role: "user",
                clear_at: None,
                content: answers.iter().map(BlockOut::from).collect(),
            },
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum BlockOut<'a> {
    Text {
        text: &'a str,
    },
    ToolUse {
        id: &'a str,
        name: &'a str,
        input: &'a RawValue,
    },
    ToolResult {
        tool_use_id: &'a str,
        content: &'a str,
        is_error: bool,
    },
    #[serde(untagged)]
    Opaque(&'a RawValue),
}

impl<'a> From<&'a Block> for BlockOut<'a> {
    fn from(block: &'a Block) -> Self {
        match block {
            Block::Text(text) => Self::Text { text },
            Block::Call(call) => Self::ToolUse {
                id: call.id(),
                name: call.name(),
                input: call.input(),
            },
            Block::Opaque(raw) => Self::Opaque(raw),
        }
    }
}

impl<'a> From<&'a ToolAnswer> for BlockOut<'a> {
    fn from(answer: &'a ToolAnswer) -> Self {
        match answer.outcome() {
            ToolOutcome::Done(text) => Self::ToolResult {
                tool_use_id: answer.call_id(),
                content: text,
                is_error: false,
            },
            ToolOutcome::Failed(reason) => Self::ToolResult {
                tool_use_id: answer.call_id(),
                content: reason,
                is_error: true,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::json;

    use super::*;
    use crate::conversation::{Ending, Talk, ToolCall, Toolbox};

    fn config() -> Config {
        Config::new("key", "claude-opus-5-6", "claude-sonnet-5-6", "high", 8000)
    }

    fn raw(json: &str) -> Box<RawValue> {
        RawValue::from_string(json.to_owned()).unwrap()
    }

    #[test]
    fn a_schema_is_sent_with_its_fields_in_the_order_they_were_written_in() {
        let prompt = Prompt::new(
            "read the ad".to_owned(),
            String::new(),
            "Blue sofa, no stains".to_owned(),
            json!({ "properties": { "variable": {}, "says": {}, "value": {} } }),
        );

        let body = PromptOut::new(&prompt, &[], &config(), "claude-opus-5-6");

        assert_eq!(
            body.output_config.to_string(),
            r#"{"effort":"high","format":{"type":"json_schema","schema":{"properties":{"variable":{},"says":{},"value":{}}}}}"#
        );
    }

    #[test]
    fn the_reference_is_the_part_a_provider_can_cache_and_without_one_the_instructions_are() {
        let prompt = Prompt::new(
            "read the order".to_owned(),
            "the catalogue".to_owned(),
            "{\"want\":\"a Camry\"}".to_owned(),
            json!({ "type": "object" }),
        );

        let without_reference = Prompt::new(
            "read the order".to_owned(),
            String::new(),
            "{\"want\":\"a Camry\"}".to_owned(),
            json!({ "type": "object" }),
        );

        let body = PromptOut::new(&prompt, &[], &config(), "claude-opus-5-6");
        let without = PromptOut::new(&without_reference, &[], &config(), "claude-opus-5-6");

        assert_eq!(
            serde_json::to_value(&body).unwrap(),
            json!({
                "model": "claude-opus-5-6",
                "max_tokens": 8000,
                "stream": true,
                "output_config": {
                    "effort": "high",
                    "format": { "type": "json_schema", "schema": { "type": "object" } },
                },
                "system": [
                    { "type": "text", "text": "read the order" },
                    {
                        "type": "text",
                        "text": "the catalogue",
                        "cache_control": { "type": "ephemeral" },
                    },
                ],
                "messages": [{
                    "role": "user",
                    "content": [{ "type": "text", "text": "{\"want\":\"a Camry\"}" }],
                }],
            })
        );
        assert_eq!(
            serde_json::to_value(&without).unwrap()["system"],
            json!([{
                "type": "text",
                "text": "read the order",
                "cache_control": { "type": "ephemeral" },
            }])
        );
    }

    #[test]
    fn a_conversation_goes_with_its_instructions_and_reference_marked_for_the_cache() {
        let conversation = Conversation::new(
            "You price furniture.".to_owned(),
            "Prices are in AED.".to_owned(),
            vec![
                Message::User("What does the blue sofa cost?".to_owned()),
                Message::System("The shopper spends at most 2,000 AED.".to_owned()),
                Message::Model(Reply::new(vec![
                    Block::Opaque(raw(r#"{"type":"thinking","thinking":"","signature":"s1"}"#)),
                    Block::Text("Looking.".to_owned()),
                    Block::Call(ToolCall::new("c1", "price", raw(r#"{"item":"Blue sofa"}"#))),
                    Block::Call(ToolCall::new("c2", "price", raw(r#"{"item":"Red chair"}"#))),
                ])),
                Message::Answers(vec![
                    ToolAnswer::new(
                        &ToolCall::new("c1", "price", raw("{}")),
                        ToolOutcome::Done("1,000 AED".to_owned()),
                    ),
                    ToolAnswer::new(
                        &ToolCall::new("c2", "price", raw("{}")),
                        ToolOutcome::Failed("no such item".to_owned()),
                    ),
                ]),
            ],
        );
        let tools = [
            Tool::new("find", "an item by its words", json!({ "type": "object" })),
            Tool::new("price", "an item's price", json!({ "type": "object" })),
        ];
        let config = config();

        let left = ConversationOut::new(
            &conversation,
            &tools,
            &[],
            Calls::Left,
            &config,
            "claude-sonnet-5-6",
        );
        let spent = ConversationOut::new(
            &conversation,
            &tools,
            &[],
            Calls::Spent,
            &config,
            "claude-sonnet-5-6",
        );
        let toolless = ConversationOut::new(
            &conversation,
            &[],
            &[],
            Calls::Left,
            &config,
            "claude-sonnet-5-6",
        );

        let mut expected = json!({
            "model": "claude-sonnet-5-6",
            "max_tokens": 8000,
            "stream": true,
            "output_config": { "effort": "high" },
            "fallbacks": "default",
            "cache_control": { "type": "ephemeral" },
            "tools": [
                {
                    "name": "find",
                    "description": "an item by its words",
                    "input_schema": { "type": "object" },
                },
                {
                    "name": "price",
                    "description": "an item's price",
                    "input_schema": { "type": "object" },
                },
            ],
            "tool_choice": { "type": "auto" },
            "system": [
                {
                    "type": "text",
                    "text": "You price furniture.",
                    "cache_control": { "type": "ephemeral" },
                },
                {
                    "type": "text",
                    "text": "Prices are in AED.",
                    "cache_control": { "type": "ephemeral" },
                },
            ],
            "messages": [
                {
                    "role": "user",
                    "content": [{ "type": "text", "text": "What does the blue sofa cost?" }],
                },
                {
                    "role": "system",
                    "content": [{ "type": "text", "text": "The shopper spends at most 2,000 AED." }],
                },
                {
                    "role": "assistant",
                    "content": [
                        { "type": "thinking", "thinking": "", "signature": "s1" },
                        { "type": "text", "text": "Looking." },
                        {
                            "type": "tool_use",
                            "id": "c1",
                            "name": "price",
                            "input": { "item": "Blue sofa" },
                        },
                        {
                            "type": "tool_use",
                            "id": "c2",
                            "name": "price",
                            "input": { "item": "Red chair" },
                        },
                    ],
                },
                {
                    "role": "user",
                    "content": [
                        {
                            "type": "tool_result",
                            "tool_use_id": "c1",
                            "content": "1,000 AED",
                            "is_error": false,
                        },
                        {
                            "type": "tool_result",
                            "tool_use_id": "c2",
                            "content": "no such item",
                            "is_error": true,
                        },
                    ],
                },
            ],
        });
        assert_eq!(serde_json::to_value(&left).unwrap(), expected);

        expected["tool_choice"] = json!({ "type": "none" });
        assert_eq!(serde_json::to_value(&spent).unwrap(), expected);

        let fields = expected.as_object_mut().unwrap();
        fields.remove("tools");
        fields.remove("tool_choice");
        assert_eq!(serde_json::to_value(&toolless).unwrap(), expected);
    }

    #[test]
    fn a_reply_goes_back_to_the_model_byte_for_byte_as_it_came() {
        let answered = r#"{"stop_reason":"tool_use","content":[{"type":"thinking","thinking":"","signature":"s1"},{"type":"text","text":"Looking."},{"type":"tool_use","id":"c1","name":"price","input":{"item":"Blue sofa","colour":"blue"}}]}"#;

        let reply = read_reply(answered).unwrap();
        let calls = reply.calls().iter().map(|call| call.name()).collect::<Vec<_>>();
        let message = Message::Model(reply.clone());

        assert_eq!(reply.text(), "Looking.");
        assert_eq!(calls, ["price"]);
        assert_eq!(
            serde_json::to_string(&MessageOut::from(&message)).unwrap(),
            r#"{"role":"assistant","content":[{"type":"thinking","thinking":"","signature":"s1"},{"type":"text","text":"Looking."},{"type":"tool_use","id":"c1","name":"price","input":{"item":"Blue sofa","colour":"blue"}}]}"#
        );
    }

    #[test]
    fn a_refusal_is_declined_and_a_reply_that_stopped_short_unusable() {
        let answered = [
            r#"{"stop_reason":"refusal","stop_details":{"type":"refusal","category":"cyber"},"content":[]}"#,
            r#"{"stop_reason":"max_tokens","content":[{"type":"thinking","thinking":"","signature":"s1"}]}"#,
            r#"{"stop_reason":"max_tokens","content":[{"type":"thinking","thinking":"","signature":"s1"},{"type":"text","text":"{\"notes\": \"Big   \n\n"}]}"#,
            r#"{"stop_reason":"max_tokens","content":[{"type":"text","text":"Looking."},{"type":"tool_use","id":"c1","name":"price","input":{}}]}"#,
            r#"{"stop_reason":"model_context_window_exceeded","content":[]}"#,
            r#"{"stop_reason":"schema_enforcement_failed","content":[{"type":"text","text":"{\"notes\": \"Big"}]}"#,
        ];

        let errors = answered.map(|answered| read_reply(answered).unwrap_err().to_string());
        let paused = read_reply(r#"{"stop_reason":"pause_turn","content":[]}"#).unwrap();

        assert_eq!(
            errors,
            [
                r#"the model declined: {"type":"refusal","category":"cyber"}"#,
                "the model's answer is unusable: the reply was cut short at max_tokens while thinking, before its answer began",
                "the model's answer is unusable: the reply was cut short at max_tokens with 19 characters of its answer written, 6 of them blank",
                "the model's answer is unusable: the reply was cut short at max_tokens in the middle of a call to price",
                "the model's answer is unusable: the reply was cut short at model_context_window_exceeded while thinking, before its answer began",
                "the model's answer is unusable: the answer never fit the schema it was asked for in",
            ]
        );
        assert!(paused.is_paused());
        assert!(paused.blocks().is_empty());
    }

    #[test]
    fn the_text_blocks_are_the_answer() {
        let answered = json!({
            "stop_reason": "end_turn",
            "content": [{ "type": "text", "text": "{\"outcome\":\"search\"}" }],
        });

        let reply = read_reply(&answered.to_string()).unwrap();

        assert_eq!(read_answer(&reply).unwrap(), "{\"outcome\":\"search\"}");
    }

    #[test]
    fn the_pages_of_every_search_that_worked_are_told_and_none_working_or_made_is_no_answer() {
        let searched = |content: Value| json!({ "type": "web_search_tool_result", "tool_use_id": "s1", "content": content });
        let page = |url: &str| json!({ "type": "web_search_result", "url": url, "title": "A page", "encrypted_content": "x" });
        let failed =
            json!({ "type": "web_search_tool_result_error", "error_code": "too_many_requests" });

        let pages = [
            vec![
                searched(json!([page("https://a.test/1"), page("https://b.test/2")])),
                searched(failed.clone()),
                searched(json!([page("https://a.test/1")])),
            ],
            vec![searched(json!([]))],
            vec![searched(failed)],
            Vec::new(),
        ]
        .map(|mut content| {
            content.push(json!({ "type": "text", "text": "{}" }));
            let answered = json!({ "stop_reason": "end_turn", "content": content });
            let reply = read_reply(&answered.to_string()).unwrap();

            match read_pages(&reply) {
                Ok(pages) => pages.into_iter().collect::<Vec<_>>().join(" "),
                Err(error) => error.to_string(),
            }
        });

        assert_eq!(
            pages,
            [
                "https://a.test/1 https://b.test/2",
                "",
                "the model could not be reached: no web search worked: too_many_requests",
                "the model's answer is unusable: it answered without searching the web",
            ]
        );
    }

    struct Shop {
        tools: Vec<Tool>,
        asked: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl Toolbox for Shop {
        fn tools(&self) -> &[Tool] {
            &self.tools
        }

        fn server_tools(&self) -> &[ServerTool] {
            &[]
        }

        async fn answer(&self, call: &ToolCall) -> ToolOutcome {
            self.asked.lock().unwrap().push(call.name().to_owned());

            match call.name() {
                "find_item" => ToolOutcome::Done("item 7: Blue sofa, three seats".to_owned()),
                "price" => ToolOutcome::Done("1,234 AED".to_owned()),
                other => ToolOutcome::Failed(format!("no tool {other}")),
            }
        }
    }

    #[tokio::test]
    #[ignore = "asks Claude itself: needs ANTHROPIC_API_KEY"]
    async fn the_live_model_calls_tools_and_replies_with_their_answers() {
        let key = std::env::var("ANTHROPIC_API_KEY").unwrap();
        let claude = Claude::new(Config::new(
            &key,
            "claude-sonnet-5-6",
            "claude-sonnet-5",
            "low",
            4000,
        ));
        let conversation = Conversation::new(
            "You answer a shopper's questions about the shop's furniture. Look items up with the tools; \
             never guess an id or a price."
                .to_owned(),
            "The shop sells furniture in Dubai. Prices are in AED.".to_owned(),
            vec![
                Message::User("How much is the blue sofa?".to_owned()),
                Message::System("The shopper spends at most 2,000 AED.".to_owned()),
            ],
        );
        let shop = Shop {
            tools: vec![
                Tool::new(
                    "find_item",
                    "Finds an item by the words a shopper uses for it, and gives its id. Call it before \
                     asking anything else about an item.",
                    json!({
                        "type": "object",
                        "properties": { "words": { "type": "string" } },
                        "required": ["words"],
                    }),
                ),
                Tool::new(
                    "price",
                    "Gives an item's price, by its id from find_item.",
                    json!({
                        "type": "object",
                        "properties": {
                            "item_id": { "type": "integer" },
                            "currency": { "type": "string", "enum": ["AED"] },
                        },
                        "required": ["item_id", "currency"],
                    }),
                ),
            ],
            asked: Mutex::new(Vec::new()),
        };

        let turn = Talk::new(Box::new(claude), 5)
            .turn(
                conversation,
                &shop,
                &crate::conversation::NoJournal,
                tokio::time::Instant::now() + Duration::from_secs(60),
            )
            .await;

        let Ending::Replied(reply) = turn.ending() else {
            panic!("{:?}", turn.ending());
        };
        assert_eq!(*shop.asked.lock().unwrap(), ["find_item", "price"]);
        assert!(reply.text().contains("1,234"), "{}", reply.text());
    }

    #[test]
    fn server_tools_and_a_turn_scoped_system_message_go_beside_the_other_tools_and_messages() {
        let conversation = Conversation::new(
            "You answer.".to_owned(),
            String::new(),
            vec![
                Message::User("How much is a BYD Han?".to_owned()),
                Message::TurnSystem("It is 14:05 in Dubai.".to_owned()),
            ],
        );
        let server_tools = [ServerTool::web_search(8), ServerTool::web_fetch(5)];

        let body = ConversationOut::new(
            &conversation,
            &[],
            &server_tools,
            Calls::Left,
            &config(),
            "claude-opus-5-6",
        );
        let body = serde_json::to_value(&body).unwrap();

        assert_eq!(
            body["tools"],
            json!([
                {
                    "type": "web_search_20260318",
                    "name": "web_search",
                    "max_uses": 8,
                },
                {
                    "type": "web_fetch_20260318",
                    "name": "web_fetch",
                    "max_uses": 5,
                    "citations": { "enabled": true },
                },
            ])
        );
        assert_eq!(
            body["messages"][1],
            json!({
                "role": "system",
                "clear_at": "next_user_message",
                "content": [{ "type": "text", "text": "It is 14:05 in Dubai." }],
            })
        );
    }

    #[test]
    fn the_addresses_of_search_results_fetched_pages_and_citations_are_read_out() {
        let content = vec![
            raw(
                r#"{"type":"web_search_tool_result","tool_use_id":"s1","content":[{"type":"web_search_result","url":"https://a.test/1","title":"A","encrypted_content":"x"}]}"#,
            ),
            raw(
                r#"{"type":"web_fetch_tool_result","tool_use_id":"s2","content":{"type":"web_fetch_result","url":"https://b.test/2","content":{"type":"document","source":{"type":"text","media_type":"text/plain","data":"hi"}},"retrieved_at":null}}"#,
            ),
            raw(
                r#"{"type":"text","text":"Says so.","citations":[{"type":"web_search_result_location","url":"https://c.test/3","title":"C","encrypted_index":"y","cited_text":"so"}]}"#,
            ),
        ];
        let reply = Reply::read_content(content, false).unwrap();

        let addresses = read_addresses(&reply);

        assert_eq!(
            addresses.into_iter().collect::<Vec<_>>(),
            ["https://a.test/1", "https://b.test/2", "https://c.test/3"]
        );
    }
}
