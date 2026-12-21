use std::sync::Arc;

use async_trait::async_trait;
use llm::conversation::{ServerTool, Tool, ToolCall, ToolOutcome, Toolbox};
use shopper_actions::memory::forget::Forget;
use shopper_actions::memory::remember::Remember;
use shopper_domain::answer::Reaction;
use shopper_domain::people::Person;
use time::OffsetDateTime;
use tokio::sync::Mutex;
use tracing::warn;

use crate::skills::Skills;
use crate::wire::{ForgetIn, ReactIn, RememberIn, SkillIn};

pub struct ChatTools<'a> {
    batches: &'a dyn shopper_actions::repositories::Batches,
    skills: Arc<Skills>,
    tools: Vec<Tool>,
    server_tools: Vec<ServerTool>,
}

impl<'a> ChatTools<'a> {
    pub fn new(
        batches: &'a dyn shopper_actions::repositories::Batches,
        skills: Arc<Skills>,
    ) -> Self {
        let tools = vec![
            Tool::new(
                "react",
                "Shows a reaction on their newest message, as a person answers in a chat: 👍 agreed, 👌 done, ❤ glad, \
                 🙏 thanks, 🤝 deal, 🔥 great, 😁 funny, 🤔 pondering, ✍ noted. It goes out with your answer, and when \
                 it says all there is to say, it is the answer, with no words after it. Called again, the last one \
                 stands.",
                ReactIn::schema(),
            ),
            Tool::new(
                "remember",
                "Notes one thing about this person that will matter again, a line each.",
                RememberIn::schema(),
            ),
            Tool::new(
                "forget",
                "Forgets a fact noted about this person, as it was noted, when they say it no longer holds.",
                ForgetIn::schema(),
            ),
            Tool::new(
                "read_skill",
                "Reads a skill's page, by the name it was listed under, when the work calls for it.",
                SkillIn::schema(),
            ),
        ];
        let server_tools = vec![ServerTool::web_search(8), ServerTool::web_fetch(5)];

        Self {
            batches,
            skills,
            tools,
            server_tools,
        }
    }

    pub fn tools(&self) -> &[Tool] {
        &self.tools
    }

    pub fn server_tools(&self) -> &[ServerTool] {
        &self.server_tools
    }

    pub fn for_turn<'b>(&'b self, person: &'b Person, now: OffsetDateTime) -> ChatTurnTools<'b> {
        ChatTurnTools {
            person,
            now,
            reaction: Mutex::new(None),
            chat: self,
        }
    }
}

pub struct ChatTurnTools<'a> {
    person: &'a Person,
    now: OffsetDateTime,
    reaction: Mutex<Option<Reaction>>,
    chat: &'a ChatTools<'a>,
}

#[derive(Debug, thiserror::Error)]
enum ToolError {
    #[error("there is no tool called {0}")]
    Unknown(String),
    #[error("the call can't be read: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Remember(#[from] shopper_actions::memory::remember::RememberError),
    #[error("{0}")]
    Store(#[from] shopper_actions::repositories::StoreError),
    #[error("{0}")]
    Reaction(#[from] crate::wire::ReactionError),
    #[error("there is no skill called {name:?}; the skills are {names}", names = match names.as_slice() {
        [] => "none".to_owned(),
        names => names.join(", "),
    })]
    UnknownSkill { name: String, names: Vec<String> },
}

impl ToolError {
    fn is_failure(&self) -> bool {
        matches!(self, ToolError::Remember(_) | ToolError::Store(_))
    }
}

impl ChatTurnTools<'_> {
    async fn run(&self, call: &ToolCall) -> Result<String, ToolError> {
        let input = call.input().get();

        match call.name() {
            "react" => {
                let react = serde_json::from_str::<ReactIn>(input)?;
                let reaction = react.reaction()?;
                *self.reaction.lock().await = Some(reaction);

                Ok(format!(
                    "They will see {} on their message.",
                    reaction.emoji()
                ))
            }
            "remember" => {
                let remember = serde_json::from_str::<RememberIn>(input)?;
                let fact = Remember::new(self.chat.batches)
                    .run(self.person.telegram(), remember.fact(), self.now)
                    .await?;

                Ok(format!("Noted as a fact: {}", fact.text()))
            }
            "forget" => {
                let forget = serde_json::from_str::<ForgetIn>(input)?;
                Forget::new(self.chat.batches).run(self.person.telegram(), forget.fact()).await?;

                Ok(format!("Forgotten: {}", forget.fact()))
            }
            "read_skill" => {
                let skill = serde_json::from_str::<SkillIn>(input)?;
                match self.chat.skills.page(skill.name()) {
                    Some(page) => Ok(page.to_owned()),
                    None => Err(ToolError::UnknownSkill {
                        name: skill.name().to_owned(),
                        names: self.chat.skills.names(),
                    }),
                }
            }
            unknown => Err(ToolError::Unknown(unknown.to_owned())),
        }
    }

    pub async fn reaction(&self) -> Option<Reaction> {
        *self.reaction.lock().await
    }
}

#[async_trait]
impl Toolbox for ChatTurnTools<'_> {
    fn tools(&self) -> &[Tool] {
        self.chat.tools()
    }

    fn server_tools(&self) -> &[ServerTool] {
        self.chat.server_tools()
    }

    async fn answer(&self, call: &ToolCall) -> ToolOutcome {
        match self.run(call).await {
            Ok(answer) => ToolOutcome::Done(answer),
            Err(error) if error.is_failure() => {
                warn!(tool = call.name(), %error, "a tool's call failed");
                ToolOutcome::Failed(error.to_string())
            }
            Err(error) => ToolOutcome::Failed(error.to_string()),
        }
    }
}
