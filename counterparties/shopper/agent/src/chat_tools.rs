use std::sync::Arc;

use async_trait::async_trait;
use llm::conversation::{ServerTool, Tool, ToolCall, ToolOutcome, Toolbox};
use shopper_actions::chat::Chat;
use shopper_actions::memory::forget::Forget;
use shopper_actions::memory::remember::Remember;
use shopper_actions::repositories::{Batches, SessionRepository};
use shopper_actions::tasks::TaskTables;
use shopper_actions::tasks::list_tasks::ListTasks;
use shopper_actions::tasks::read_task::ReadTask;
use shopper_actions::tasks::start_task::{StartTask, Started};
use shopper_actions::tasks::stop_task::StopTask;
use shopper_actions::tasks::tell_task::TellTask;
use shopper_domain::answer::Reaction;
use shopper_domain::message::MessageId;
use shopper_domain::people::Person;
use shopper_domain::session::SessionId;
use time::OffsetDateTime;
use tokio::sync::Mutex;
use tracing::warn;

use crate::skills::Skills;
use crate::wire::{
    ForgetIn, ListTasksIn, ReactIn, RememberIn, SkillIn, StartTaskIn, TaskIn, TellTaskIn,
};

#[derive(Clone)]
pub struct ChatBackend<'a> {
    pub batches: &'a dyn Batches,
    pub sessions: &'a dyn SessionRepository,
    pub tasks: TaskTables<'a>,
    pub skills: Arc<Skills>,
    pub task_edition: String,
    pub chat: &'a dyn Chat,
}

pub struct ChatTools<'a> {
    batches: &'a dyn Batches,
    sessions: &'a dyn SessionRepository,
    tasks: TaskTables<'a>,
    task_edition: String,
    skills: Arc<Skills>,
    chat: &'a dyn Chat,
    tools: Vec<Tool>,
    server_tools: Vec<ServerTool>,
}

impl<'a> ChatTools<'a> {
    pub fn new(backend: ChatBackend<'a>) -> Self {
        let ChatBackend {
            batches,
            sessions,
            tasks,
            skills,
            task_edition,
            chat,
        } = backend;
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
            Tool::new(
                "start_task",
                "Starts a task for one thing to buy or find out: a title and a brief. It gives a live message as a reply to their message, works in the background, and reports to you when done.",
                StartTaskIn::schema(),
            ),
            Tool::new(
                "tell_task",
                "Tells a task words: a change to what it looks for, or a question about what it read. Its answer comes back as a report.",
                TellTaskIn::schema(),
            ),
            Tool::new(
                "stop_task",
                "Stops a task for good, dropping what it has open.",
                TaskIn::schema(),
            ),
            Tool::new(
                "list_tasks",
                "Lists the person's tasks, ended ones too when asked, a line each.",
                ListTasksIn::schema(),
            ),
            Tool::new(
                "read_task",
                "Reads one task: what it reported, its plan, its searches and how many listings it found.",
                TaskIn::schema(),
            ),
            Tool::new(
                "show_picks",
                "Shows this person a task's picks, each as a message of its own after your words.",
                TaskIn::schema(),
            ),
            Tool::new(
                "show_listings",
                "Shows this person a few listings a task found, with numbers, titles, prices and links.",
                crate::wire::ShowListingsIn::schema(),
            ),
        ];
        let server_tools = vec![ServerTool::web_search(8), ServerTool::web_fetch(5)];

        Self {
            batches,
            sessions,
            tasks,
            task_edition,
            skills,
            chat,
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

    pub fn skill_index(&self) -> String {
        self.skills.index()
    }

    pub fn for_turn<'b>(
        &'b self,
        person: &'b Person,
        session: SessionId,
        asked: MessageId,
        now: OffsetDateTime,
    ) -> ChatTurnTools<'b> {
        ChatTurnTools {
            person,
            session,
            asked,
            now,
            reaction: Mutex::new(None),
            chat: self,
        }
    }
}

pub struct ChatTurnTools<'a> {
    person: &'a Person,
    session: SessionId,
    asked: MessageId,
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
    #[error("this person has no task {0}")]
    UnknownTask(shopper_domain::task::TaskId),
    #[error("{0}")]
    Task(String),
    #[error("{0}")]
    Chat(String),
}

impl ToolError {
    fn is_failure(&self) -> bool {
        matches!(
            self,
            ToolError::Remember(_) | ToolError::Store(_) | ToolError::Task(_)
        )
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
            "start_task" => {
                let start = serde_json::from_str::<StartTaskIn>(input)?;
                let started = StartTask::new(
                    self.chat.tasks.tasks,
                    self.chat.batches,
                    &self.chat.task_edition,
                )
                .run(
                    self.session,
                    call.id(),
                    self.person,
                    self.asked,
                    start.title(),
                    start.brief(),
                    self.now,
                )
                .await
                .map_err(|error| ToolError::Task(error.to_string()))?;
                match started {
                    Started::New(task) => Ok(format!(
                        "Started task {} \"{}\". Its live message appears under their message.",
                        task.id(),
                        task.title()
                    )),
                    Started::Before(task) => Ok(format!(
                        "Nothing new was started: this turn was cut off and is taken again, and it had started task {} \"{}\" already. If you meant another, call start_task again.",
                        task.id(),
                        task.title()
                    )),
                }
            }
            "tell_task" => {
                let tell = serde_json::from_str::<TellTaskIn>(input)?;
                let task =
                    TellTask::new(self.chat.tasks.tasks, self.chat.sessions, self.chat.batches)
                        .run(self.person.telegram(), tell.task(), tell.words(), self.now)
                        .await
                        .map_err(|error| ToolError::Task(error.to_string()))?;
                Ok(format!("Told task {} \"{}\".", task.id(), task.title()))
            }
            "stop_task" => {
                let stop = serde_json::from_str::<TaskIn>(input)?;
                let task =
                    StopTask::new(self.chat.tasks.tasks, self.chat.sessions, self.chat.batches)
                        .run(self.person.telegram(), stop.task())
                        .await
                        .map_err(|error| ToolError::Task(error.to_string()))?;
                Ok(format!("Stopped task {} \"{}\".", task.id(), task.title()))
            }
            "list_tasks" => {
                let list = serde_json::from_str::<ListTasksIn>(input)?;
                let tasks = ListTasks::new(self.chat.tasks.tasks)
                    .run(self.person.telegram(), list.include_ended())
                    .await?;
                match tasks.as_slice() {
                    [] => Ok("They have no tasks yet.".to_owned()),
                    tasks => Ok(tasks
                        .iter()
                        .map(|task| {
                            format!(
                                "- {} \"{}\": {}",
                                task.id(),
                                task.title(),
                                task.state().name()
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n")),
                }
            }
            "read_task" => {
                let read = serde_json::from_str::<TaskIn>(input)?;
                let reading = ReadTask::new(self.chat.tasks)
                    .run(read.task())
                    .await?
                    .filter(|reading| reading.task.person() == self.person.telegram())
                    .ok_or(ToolError::UnknownTask(read.task()))?;
                Ok(reading.words())
            }
            "show_picks" => {
                let read = serde_json::from_str::<TaskIn>(input)?;
                let reading = ReadTask::new(self.chat.tasks)
                    .run(read.task())
                    .await?
                    .filter(|reading| reading.task.person() == self.person.telegram())
                    .ok_or(ToolError::UnknownTask(read.task()))?;
                let picks = reading
                    .reports
                    .iter()
                    .rev()
                    .find_map(|report| report.body().picks())
                    .ok_or_else(|| {
                    ToolError::Task(format!("task {} has reported no picks", read.task()))
                })?;
                let mut count = 0;
                for pick in picks.picks() {
                    let score = pick
                        .score()
                        .map_or("no score".to_owned(), |s| format!("{}/100", s.value()));
                    let price = pick.price().unwrap_or("price not said");
                    let mut text = format!("{} — {price}. Meets your needs: {score}", pick.name());
                    for judged in pick.judged() {
                        text.push_str(&format!(
                            "\n{}: {}",
                            judged.need().what(),
                            judged.meets().name()
                        ));
                    }
                    if let Some(against) = pick.speaks_against() {
                        text.push_str(&format!("\nAgainst: {against}"));
                    }
                    self.chat
                        .chat
                        .say(self.person.telegram(), &text)
                        .await
                        .map_err(|e| ToolError::Chat(e.to_string()))?;
                    count += 1;
                }
                Ok(format!("Showed {count} picks."))
            }
            "show_listings" => {
                let show = serde_json::from_str::<crate::wire::ShowListingsIn>(input)?;
                let reading = ReadTask::new(self.chat.tasks)
                    .run(show.task())
                    .await?
                    .filter(|reading| reading.task.person() == self.person.telegram())
                    .ok_or(ToolError::UnknownTask(show.task()))?;
                let shown = show.numbers();
                if shown.is_empty() || shown.len() > 5 {
                    return Err(ToolError::Task("show 1 to 5 listings".to_owned()));
                }
                let mut lines = Vec::new();
                for number in &shown {
                    let listing = reading
                        .listings
                        .iter()
                        .find(|l| l.number() == *number)
                        .ok_or_else(|| {
                            ToolError::Task(format!("this task has no listing #{}", number.value()))
                        })?;
                    let link = listing.url().map(|u| format!("\n{u}")).unwrap_or_default();
                    lines.push(format!(
                        "#\"{}\" from {}{link}",
                        listing.title(),
                        listing.counterparty().as_str()
                    ));
                }
                self.chat
                    .chat
                    .say(self.person.telegram(), &lines.join("\n\n"))
                    .await
                    .map_err(|e| ToolError::Chat(e.to_string()))?;
                Ok(format!("Showed {} listings.", shown.len()))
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
