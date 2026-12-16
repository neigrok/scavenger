use std::time::Duration;

use async_trait::async_trait;
use llm::conversation::{Block, Conversation, Ending, Message, Reply, Talk, Toolbox};
use shopper_actions::agent::{Agent, AgentError};
use shopper_domain::people::Person;
use shopper_domain::transcript::Line;
use tracing::info;

// who the shopper is and what an order holds: the same for every turn, so the model reads it from cache
const INSTRUCTIONS: &str = include_str!("instructions.md");
const ORDER_CONTENT: &str = include_str!("../../../../docs/order-content.md");

// a model playing the shopper: each turn it reads the person's chat and may call its tools, then answers in time
pub struct LlmAgent {
    talk: Talk,
    toolbox: Box<dyn Toolbox>,
    most_time: Duration,
}

impl LlmAgent {
    pub fn new(talk: Talk, toolbox: Box<dyn Toolbox>, most_time: Duration) -> Self {
        Self {
            talk,
            toolbox,
            most_time,
        }
    }
}

#[async_trait]
impl Agent for LlmAgent {
    async fn take_turn(&self, person: &Person, chat: &[Line<'_>]) -> Result<String, AgentError> {
        // the model speaks after a person, so an answer whose message is past the lines read is left out
        let said = chat
            .iter()
            .skip_while(|line| matches!(line, Line::Answered(_)))
            .map(|line| match line {
                Line::Wrote(message) => Message::User(message.text().to_owned()),
                Line::Answered(answer) => {
                    Message::Model(Reply::new(vec![Block::Text(answer.text().to_owned())]))
                }
            })
            .collect();
        let standing = Message::System(format!("You are talking with {}.", person.name()));
        let conversation =
            Conversation::new(INSTRUCTIONS.to_owned(), ORDER_CONTENT.to_owned(), said)
                .with_message(standing);

        let turn = self.talk.turn(conversation, &*self.toolbox);
        let Ok(turn) = tokio::time::timeout(self.most_time, turn).await else {
            return Err(AgentError::new(&format!(
                "the turn ran past its {} s",
                self.most_time.as_secs()
            )));
        };

        let called = turn
            .steps()
            .iter()
            .flat_map(|step| match step {
                Message::Model(reply) => {
                    reply.calls().iter().map(|call| call.name().to_owned()).collect()
                }
                Message::User(_) | Message::System(_) | Message::Answers(_) => Vec::new(),
            })
            .collect::<Vec<_>>();
        info!(person = person.name(), tools = ?called, "the agent took its turn");

        let reply = match turn.ending() {
            Ending::Replied(reply) => reply,
            Ending::Failed(error) => return Err(AgentError::new(&error.to_string())),
        };

        // Telegram refuses a message of blank space, and would keep refusing it
        let said = reply.text();
        if said.trim().is_empty() {
            return Err(AgentError::new("the model answered with blank space"));
        }

        Ok(said)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    use llm::LlmError;
    use llm::conversation::{Calls, Talker, Tool, ToolCall, ToolOutcome};
    use serde_json::json;
    use serde_json::value::RawValue;
    use shopper_domain::answer::Answer;
    use shopper_domain::message::{Message as Written, MessageNumber};
    use shopper_domain::people::TelegramId;

    use super::*;

    // replies as scripted, keeping what it was shown each time: its tools, then the conversation
    struct ScriptedModel {
        replies: Mutex<VecDeque<Reply>>,
        seen: Arc<Mutex<Vec<Vec<String>>>>,
    }

    #[async_trait]
    impl Talker for ScriptedModel {
        async fn reply(
            &self,
            conversation: &Conversation,
            tools: &[Tool],
            _: Calls,
        ) -> Result<Reply, LlmError> {
            let tools = tools.iter().map(|tool| format!("tool {}", tool.name()));
            let messages = conversation.messages().iter().map(|message| match message {
                Message::User(text) => format!("user: {text}"),
                Message::System(text) => format!("system: {text}"),
                Message::Model(reply) => format!("model: {}", reply.text()),
                Message::Answers(answers) => format!("answers: {:?}", answers[0].outcome()),
            });
            self.seen.lock().unwrap().push(tools.chain(messages).collect());

            Ok(self.replies.lock().unwrap().pop_front().unwrap())
        }
    }

    struct FakeFinders {
        tools: Vec<Tool>,
    }

    #[async_trait]
    impl Toolbox for FakeFinders {
        fn tools(&self) -> &[Tool] {
            &self.tools
        }

        async fn answer(&self, call: &ToolCall) -> ToolOutcome {
            ToolOutcome::Done(format!("{} -> Dubizzle, CarSwitch", call.name()))
        }
    }

    #[tokio::test]
    async fn a_turn_reads_the_chat_from_the_persons_first_words_and_answers_once_its_tools_are_done()
     {
        let john = Person::new("John Doe", TelegramId::new(100));
        let greeting = Answer::new(john.telegram(), MessageNumber::new(1), "Hi!");
        let sofa = Written::new(john.telegram(), MessageNumber::new(2), "A sofa");
        let colour = Answer::new(john.telegram(), MessageNumber::new(2), "Which colour?");
        let looking = Written::new(
            john.telegram(),
            MessageNumber::new(4),
            "What can you look for?",
        );

        let finders_call = ToolCall::new(
            "call-1",
            "list_finders",
            RawValue::from_string("{}".to_owned()).unwrap(),
        );
        let model = ScriptedModel {
            replies: Mutex::new(VecDeque::from([
                Reply::new(vec![Block::Call(finders_call)]),
                Reply::new(vec![Block::Text(
                    "Cars and more, on Dubizzle and CarSwitch.".to_owned(),
                )]),
            ])),
            seen: Arc::new(Mutex::new(Vec::new())),
        };
        let seen = Arc::clone(&model.seen);
        let finders = FakeFinders {
            tools: vec![Tool::new("list_finders", "Lists the finders", json!({}))],
        };
        let agent = LlmAgent::new(
            Talk::new(Box::new(model), 10),
            Box::new(finders),
            Duration::from_secs(120),
        );

        let chat = [
            Line::Answered(&greeting),
            Line::Wrote(&sofa),
            Line::Answered(&colour),
            Line::Wrote(&looking),
        ];
        let said = agent.take_turn(&john, &chat).await;

        let seen = seen.lock().unwrap().clone();
        assert_eq!(
            said,
            Ok("Cars and more, on Dubizzle and CarSwitch.".to_owned())
        );
        assert_eq!(
            seen,
            [
                vec![
                    "tool list_finders",
                    "user: A sofa",
                    "model: Which colour?",
                    "user: What can you look for?",
                    "system: You are talking with John Doe.",
                ],
                vec![
                    "tool list_finders",
                    "user: A sofa",
                    "model: Which colour?",
                    "user: What can you look for?",
                    "system: You are talking with John Doe.",
                    "model: ",
                    "answers: Done(\"list_finders -> Dubizzle, CarSwitch\")",
                ],
            ]
        );
    }
}
