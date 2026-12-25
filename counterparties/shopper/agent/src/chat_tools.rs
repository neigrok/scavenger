use std::collections::HashSet;
use std::sync::Arc;

use async_trait::async_trait;
use counterparty::placing::port::Broker;
use llm::conversation::{Message, ServerTool, Tool, ToolCall, ToolOutcome, Toolbox};
use shopper_actions::agent::Said;
use shopper_actions::memory::forget::Forget;
use shopper_actions::memory::remember::Remember;
use shopper_actions::repositories::{Batches, SessionRepository};
use shopper_actions::tasks::TaskTables;
use shopper_actions::tasks::list_tasks::ListTasks;
use shopper_actions::tasks::read_task::ReadTask;
use shopper_actions::tasks::show_offers::{ShowError, ShowOffers};
use shopper_actions::tasks::start_task::{Buyers, StartTask, Started};
use shopper_actions::tasks::stop_task::StopTask;
use shopper_actions::tasks::tell_task::TellTask;
use shopper_actions::tasks::watch_task::WatchTask;
use shopper_domain::answer::Showing;
use shopper_domain::message::MessageId;
use shopper_domain::people::Person;
use shopper_domain::session::SessionId;
use shopper_domain::task::Task;
use time::OffsetDateTime;
use tracing::warn;

use crate::skills::Skills;
use crate::wire::{
    ForgetIn, ListTasksIn, ReactIn, RememberIn, ShowListingsIn, SkillIn, StartTaskIn, TaskIn,
    TellTaskIn, WatchTaskIn,
};

#[derive(Clone)]
pub struct ChatBackend<'a> {
    pub batches: &'a dyn Batches,
    pub sessions: &'a dyn SessionRepository,
    pub tasks: TaskTables<'a>,
    pub skills: Arc<Skills>,
    pub buyers: Buyers,
    pub broker: &'a dyn Broker,
}

pub struct ChatTools<'a> {
    batches: &'a dyn Batches,
    sessions: &'a dyn SessionRepository,
    tasks: TaskTables<'a>,
    buyers: Buyers,
    skills: Arc<Skills>,
    broker: &'a dyn Broker,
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
            buyers,
            broker,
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
                "Tells a task words: a change to what it looks for, what they have against an offer, or a question about what it read. Its answer comes back as a report.",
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
                "Reads one task: what it reported and advised, what decides its purchase, its plan, its searches and how many listings it found.",
                TaskIn::schema(),
            ),
            Tool::new(
                "watch_task",
                "Watches a task on a schedule: its listing searches run now and again at the cadence, and for the days asked, telling of an offer that beats what it advised. Works on a reported task or one just started; false stops watching it.",
                WatchTaskIn::schema(),
            ),
            Tool::new(
                "show_advice",
                "Shows this person the offer a task last advised, and the one beside it if there is one, each as a message of its own after your words. Call it before you write them.",
                TaskIn::schema(),
            ),
            Tool::new(
                "show_listings",
                "Shows this person a few listings a task found, at most five, each as a message of its own after your words.",
                ShowListingsIn::schema(),
            ),
        ];
        let server_tools = vec![ServerTool::web_search(8), ServerTool::web_fetch(5)];

        Self {
            batches,
            sessions,
            tasks,
            buyers,
            skills,
            broker,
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
            chat: self,
        }
    }
}

pub struct ChatTurnTools<'a> {
    person: &'a Person,
    session: SessionId,
    asked: MessageId,
    now: OffsetDateTime,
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
    Show(#[from] ShowError),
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
                let started = StartTask::new(self.chat.tasks, self.chat.batches, &self.chat.buyers)
                    .run(
                        self.session,
                        call.id(),
                        self.person,
                        self.asked,
                        start.title(),
                        start.brief(),
                        &start.aim(),
                        self.now,
                    )
                    .await
                    .map_err(|error| ToolError::Task(error.to_string()))?;
                let named = |task: &Task| format!("{} \"{}\"", task.id(), task.title());
                match started {
                    Started::New(tasks) => Ok(match tasks.as_slice() {
                        [task] => format!(
                            "Started task {}. Its live message appears under their message.",
                            named(task)
                        ),
                        tasks => format!(
                            "Started the same thing in {} ways, so that they can compare them: {}. Each has a live \
                             message under theirs.",
                            tasks.len(),
                            tasks.iter().map(named).collect::<Vec<_>>().join(" and ")
                        ),
                    }),
                    Started::Before(tasks) => Ok(format!(
                        "Nothing new was started: this turn was cut off and is taken again, and it had started {} \
                         already. If you meant another, call start_task again.",
                        tasks.iter().map(named).collect::<Vec<_>>().join(" and ")
                    )),
                }
            }
            "tell_task" => {
                let tell = serde_json::from_str::<TellTaskIn>(input)?;
                let task = TellTask::new(self.chat.tasks.tasks, self.chat.batches)
                    .run(self.person.telegram(), tell.task(), tell.words(), self.now)
                    .await
                    .map_err(|error| ToolError::Task(error.to_string()))?;
                Ok(format!("Told task {} \"{}\".", task.id(), task.title()))
            }
            "stop_task" => {
                let stop = serde_json::from_str::<TaskIn>(input)?;
                let task = StopTask::new(
                    self.chat.tasks.tasks,
                    self.chat.sessions,
                    self.chat.tasks.schedules,
                    self.chat.batches,
                )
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
                    tasks => Ok(tasks.iter().map(Task::line).collect::<Vec<_>>().join("\n")),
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
            "watch_task" => {
                let watch = serde_json::from_str::<WatchTaskIn>(input)?;
                let cadence = watch.cadence().map_err(ToolError::Task)?;
                let task = WatchTask::new(self.chat.tasks, self.chat.batches, self.chat.broker)
                    .run(
                        self.person.telegram(),
                        watch.task(),
                        watch.watch(),
                        watch.days(),
                        cadence,
                        self.now,
                    )
                    .await
                    .map_err(|e| ToolError::Task(e.to_string()))?;
                Ok(format!(
                    "Task {} \"{}\" is {}.",
                    task.id(),
                    task.title(),
                    task.state().name()
                ))
            }
            "show_advice" => {
                let offers = self.showings(call).await?.len();

                Ok(format!(
                    "What it advised, {offers} in all, goes out after your words, each a message of its own. Now write \
                     those words: nothing you wrote before this reaches them."
                ))
            }
            "show_listings" => {
                let listings = self.showings(call).await?.len();

                Ok(format!(
                    "These listings, {listings} in all, go out after your words, each a message of its own."
                ))
            }
            unknown => Err(ToolError::Unknown(unknown.to_owned())),
        }
    }

    async fn showings(&self, call: &ToolCall) -> Result<Vec<Showing>, ToolError> {
        let show = ShowOffers::new(self.chat.tasks);
        let person = self.person.telegram();
        let input = call.input().get();

        match call.name() {
            "show_advice" => {
                let advice = serde_json::from_str::<TaskIn>(input)?;
                Ok(show.advised(person, advice.task()).await?)
            }
            "show_listings" => {
                let listings = serde_json::from_str::<ShowListingsIn>(input)?;
                Ok(show.listings(person, listings.task(), &listings.numbers()).await?)
            }
            _ => Ok(Vec::new()),
        }
    }

    // what the turn comes to: its last words, with the reaction and the listings its calls asked for. Read from the
    // transcript, so a turn that went on after a restart keeps what it asked for before
    pub async fn said(&self, words: &str, messages: &[Message]) -> Said {
        let opened = messages.iter().rposition(|message| matches!(message, Message::TurnSystem(_)));
        let taken = &messages[opened.unwrap_or(0)..];

        let mut done = HashSet::new();
        let mut calls = Vec::new();
        for message in taken {
            match message {
                Message::Model(reply) => calls.extend(reply.calls()),
                Message::Answers(answers) => {
                    let ran = answers
                        .iter()
                        .filter(|answer| matches!(answer.outcome(), ToolOutcome::Done(_)));
                    done.extend(ran.map(|answer| answer.call_id()));
                }
                Message::User(_) | Message::System(_) | Message::TurnSystem(_) => {}
            }
        }

        let mut reaction = None;
        let mut showings = Vec::new();
        for call in calls.into_iter().filter(|call| done.contains(call.id())) {
            if call.name() == "react" {
                let react = serde_json::from_str::<ReactIn>(call.input().get()).ok();
                reaction = react.and_then(|react| react.reaction().ok()).or(reaction);
            }

            match self.showings(call).await {
                Ok(asked) => {
                    for showing in asked {
                        if !showings.contains(&showing) {
                            showings.push(showing);
                        }
                    }
                }
                Err(error) => {
                    warn!(tool = call.name(), %error, "what an answer was to show can't be shown any more");
                }
            }
        }

        Said::new(words).with_reaction(reaction).with_showings(showings)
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
