use std::time::Duration;

use llm::conversation::{Conversation, Ending, Journal, Message, ServerTool, Talk, Tool, Toolbox};
use serde_json::json;
use sha2::{Digest, Sha256};
use shopper_actions::agent::{AgentError, TurnFailure};
use tokio::time::Instant;

// what every agent of the shopper's sessions has: its instructions, the skills it may read, the edition all that makes
// of it, and how it takes a turn on from a transcript
pub struct SessionTalk {
    talk: Talk,
    instructions: &'static str,
    reference: String,
    edition: String,
    most_time: Duration,
}

impl SessionTalk {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        talk: Talk,
        most_time: Duration,
        instructions: &'static str,
        skill_index: &str,
        tools: &[Tool],
        server_tools: &[ServerTool],
        model: &str,
        effort: &str,
    ) -> Self {
        let reference = format!(
            "What a buyer needs to know of a field, read by name with read_skill when the work calls for it:\n{skill_index}"
        );

        let tools = tools
            .iter()
            .map(|tool| {
                json!({
                    "name": tool.name(),
                    "description": tool.description(),
                    "input_schema": tool.input_schema(),
                })
            })
            .chain(server_tools.iter().map(ServerTool::spec))
            .collect::<Vec<_>>();
        let tools = json!(tools).to_string();

        let mut sha256 = Sha256::new();
        for part in [model, effort, instructions, &reference, &tools] {
            sha256.update((part.len() as u64).to_le_bytes());
            sha256.update(part.as_bytes());
        }
        let edition = sha256.finalize().iter().map(|byte| format!("{byte:02x}")).collect();

        Self {
            talk,
            instructions,
            reference,
            edition,
            most_time,
        }
    }

    pub fn edition(&self) -> &str {
        &self.edition
    }

    // when a turn begun now is out of time
    pub fn until(&self) -> Instant {
        Instant::now() + self.most_time
    }

    // the transcript with all the turn added to it, and the turn's last words, blank when it said all by its calls
    pub async fn take(
        &self,
        messages: Vec<Message>,
        toolbox: &dyn Toolbox,
        journal: &dyn Journal,
        until: Instant,
    ) -> Result<(Vec<Message>, String), TurnFailure> {
        let conversation = Conversation::new(
            self.instructions.to_owned(),
            self.reference.clone(),
            messages,
        );
        let turn = self.talk.turn(conversation, toolbox, journal, until).await;

        let words = match turn.ending() {
            Ending::Replied(reply) => reply.text().trim().to_owned(),
            Ending::Silent => String::new(),
            Ending::Failed(error) => return Err(AgentError::new(&error.to_string()).into()),
            Ending::OutOfTime => {
                let reason = format!("the turn ran past its {} s", self.most_time.as_secs());
                return Err(AgentError::new(&reason).into());
            }
            Ending::Unkept(error) => return Err(TurnFailure::Journal(error.to_string())),
        };

        Ok((turn.conversation().messages().to_vec(), words))
    }
}
