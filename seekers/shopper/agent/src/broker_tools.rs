use async_trait::async_trait;
use llm::conversation::{Tool, ToolCall, ToolOutcome, Toolbox};
use seeker::finders::{Finder, FinderState};
use seeker::port::{Broker, Window};
use serde::Serialize;
use serde_json::json;

// the broker as the agent's tools: each call is one read or write on the broker, answered in JSON
pub struct BrokerTools {
    broker: Box<dyn Broker>,
    tools: Vec<Tool>,
}

impl BrokerTools {
    pub fn new(broker: Box<dyn Broker>) -> Self {
        let tools = vec![Tool::new(
            "list_finders",
            "Lists the finders registered with the broker. Each finder looks in one place, a website or a \
             set of Telegram chats, for what an order asks, and its title and description say where and \
             for what. What they cover is all you can look for.",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        )];

        Self { broker, tools }
    }
}

#[derive(Serialize)]
struct FinderOut<'a> {
    id: &'a str,
    title: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<&'a str>,
}

impl<'a> From<&'a Finder> for FinderOut<'a> {
    fn from(finder: &'a Finder) -> Self {
        Self {
            id: finder.id().as_str(),
            title: finder.title(),
            description: finder.description(),
        }
    }
}

#[derive(Serialize)]
struct FindersOut<'a> {
    finders: Vec<FinderOut<'a>>,
    total: u64,
}

#[async_trait]
impl Toolbox for BrokerTools {
    fn tools(&self) -> &[Tool] {
        &self.tools
    }

    async fn answer(&self, call: &ToolCall) -> ToolOutcome {
        match call.name() {
            "list_finders" => {
                let listed =
                    self.broker.finders(Some(FinderState::Registered), Window::new(0, 100)).await;
                let listed = match listed {
                    Ok(listed) => listed,
                    Err(error) => return ToolOutcome::Failed(error.to_string()),
                };

                let finders = FindersOut {
                    finders: listed.items().iter().map(FinderOut::from).collect(),
                    total: listed.total(),
                };

                match serde_json::to_string(&finders) {
                    Ok(text) => ToolOutcome::Done(text),
                    Err(error) => ToolOutcome::Failed(error.to_string()),
                }
            }
            unknown => ToolOutcome::Failed(format!("there is no tool called {unknown}")),
        }
    }
}
