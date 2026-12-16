use std::time::Duration;

use async_trait::async_trait;
use llm::conversation::{Block, Conversation, Ending, Message, Reply, Talk};
use shopper_actions::agent::{Agent, AgentError, Briefing};
use shopper_domain::transcript::Line;
use tracing::info;

use crate::tools::ShopperTools;
use crate::wire::RequestOut;

// who the shopper is and what an order holds: the same for every turn, so the model reads it from cache
const INSTRUCTIONS: &str = include_str!("instructions.md");
const ORDER_CONTENT: &str = include_str!("../../../../docs/order-content.md");

// a model playing the shopper: each turn it reads the person's chat and may call its tools, then answers in time
pub struct LlmAgent<'a> {
    talk: Talk,
    tools: ShopperTools<'a>,
    most_time: Duration,
}

impl<'a> LlmAgent<'a> {
    pub fn new(talk: Talk, tools: ShopperTools<'a>, most_time: Duration) -> Self {
        Self {
            talk,
            tools,
            most_time,
        }
    }
}

#[async_trait]
impl Agent for LlmAgent<'_> {
    async fn take_turn(&self, briefing: &Briefing<'_>) -> Result<String, AgentError> {
        let person = briefing.person();

        // the model speaks after a person, so an answer whose message is past the lines read is left out
        let said = briefing
            .lines()
            .iter()
            .skip_while(|line| matches!(line, Line::Answered(_)))
            .map(|line| match line {
                Line::Wrote(message) => Message::User(message.text().to_owned()),
                Line::Answered(answer) => {
                    Message::Model(Reply::new(vec![Block::Text(answer.text().to_owned())]))
                }
            })
            .collect();

        let requests = briefing
            .requests()
            .iter()
            .map(|request| serde_json::to_string(&RequestOut::try_from(request)?))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| AgentError::new(&format!("a request can't be written: {error}")))?;
        let standing = match requests.as_slice() {
            [] => "They have no requests.".to_owned(),
            requests => format!(
                "Their requests, as they stand now:\n{}",
                requests.join("\n")
            ),
        };
        let standing = format!(
            "You are talking with {}. {standing}\nAnything else they wanted before their newest messages has no \
             search now, and only their yes starts one.",
            person.name()
        );

        let conversation =
            Conversation::new(INSTRUCTIONS.to_owned(), ORDER_CONTENT.to_owned(), said)
                .with_message(Message::System(standing));
        let toolbox = self.tools.for_turn(briefing);
        let turn = self.talk.turn(conversation, &toolbox);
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
    use llm::conversation::{Calls, Talker, Tool, ToolCall};
    use seeker::ids::ClientId;
    use seeker::port::Connection;
    use seeker::testing::FakeBroker;
    use serde_json::value::RawValue;
    use shopper_actions::testing::FakeRequests;
    use shopper_domain::answer::Answer;
    use shopper_domain::message::{Message as Written, MessageNumber};
    use shopper_domain::people::{Person, TelegramId};
    use shopper_domain::request::{Request, Terms, TurnId};

    use super::*;

    // replies as scripted, keeping the conversation as it was shown each time
    struct ScriptedModel {
        replies: Mutex<VecDeque<Reply>>,
        seen: Arc<Mutex<Vec<Vec<String>>>>,
    }

    #[async_trait]
    impl Talker for ScriptedModel {
        async fn reply(
            &self,
            conversation: &Conversation,
            _: &[Tool],
            _: Calls,
        ) -> Result<Reply, LlmError> {
            let messages = conversation.messages().iter().map(|message| match message {
                Message::User(text) => format!("user: {text}"),
                Message::System(text) => format!("system: {text}"),
                Message::Model(reply) => format!("model: {}", reply.text()),
                Message::Answers(answers) => format!("answers: {:?}", answers[0].outcome()),
            });
            self.seen.lock().unwrap().push(messages.collect());

            Ok(self.replies.lock().unwrap().pop_front().unwrap())
        }
    }

    #[tokio::test]
    async fn a_turn_reads_the_chat_from_the_persons_first_words_then_how_their_requests_stand_and_answers_once_its_tools_are_done()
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
        let lines = vec![
            Line::Answered(&greeting),
            Line::Wrote(&sofa),
            Line::Answered(&colour),
            Line::Wrote(&looking),
        ];
        let turn = TurnId::new(TelegramId::new(1), john.telegram(), MessageNumber::new(2));
        let bike_terms = Terms::new(r#"{"want":"bike"}"#);
        let bike = Request::new(turn.request(1), john.telegram(), bike_terms, "");

        let finders_call = ToolCall::new(
            "call-1",
            "list_finders",
            RawValue::from_string("{}".to_owned()).unwrap(),
        );
        let model = ScriptedModel {
            replies: Mutex::new(VecDeque::from([
                Reply::new(vec![Block::Call(finders_call)]),
                Reply::new(vec![Block::Text("Nothing just now.".to_owned())]),
            ])),
            seen: Arc::new(Mutex::new(Vec::new())),
        };
        let seen = Arc::clone(&model.seen);

        let connection = Connection::new(
            "http://broker.test/".parse().unwrap(),
            ClientId::new("shopper".to_owned()),
        );
        let broker = FakeBroker::new(connection, Vec::new());
        let requests = FakeRequests::new();
        let agent = LlmAgent::new(
            Talk::new(Box::new(model), 10),
            ShopperTools::new(TelegramId::new(1), &requests, &broker),
            Duration::from_secs(120),
        );

        let johns_requests = [bike.clone()];
        let briefing = Briefing::new(&john, lines, MessageNumber::new(4), &johns_requests);
        let said = agent.take_turn(&briefing).await;

        let standing = format!(
            "system: You are talking with John Doe. Their requests, as they stand now:\n\
             {{\"id\":\"{}\",\"state\":\"searching\",\"revision\":1,\"terms\":{{\"want\":\"bike\"}},\"notes\":\"\",\
             \"latest_change\":\"kept, and goes to the broker by itself, usually once your turn ends\"}}\n\
             Anything else they wanted before their newest messages has no search now, and only their yes \
             starts one.",
            bike.id()
        );
        let first_shown = vec![
            "user: A sofa".to_owned(),
            "model: Which colour?".to_owned(),
            "user: What can you look for?".to_owned(),
            standing,
        ];
        let called = vec![
            "model: ".to_owned(),
            r#"answers: Done("{\"finders\":[],\"total\":0}")"#.to_owned(),
        ];
        let seen = seen.lock().unwrap().clone();
        assert_eq!(said, Ok("Nothing just now.".to_owned()));
        assert_eq!(seen, [first_shown.clone(), [first_shown, called].concat()]);
    }
}
