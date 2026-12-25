use std::sync::Arc;

use counterparty::placing::port::Broker;
use llm::conversation::{Tool, ToolCall};
use shopper_actions::repositories::{Batches, StoreError};
use shopper_actions::searches::place_search::{PlaceError, PlaceSearch};
use shopper_actions::searches::read_reports::{ReadReports, ReadReportsError};
use shopper_actions::tasks::TaskTables;
use shopper_actions::tasks::plan::{PlanError, PlanTask};
use shopper_actions::tasks::report::{ReportError, ReportTask};
use shopper_actions::watches::place::PlaceWatch;
use shopper_actions::watches::settle::SettleWatches;
use shopper_domain::task::TaskId;
use shopper_domain::task_report::ReportBody;
use time::OffsetDateTime;
use tracing::warn;

use crate::skills::Skills;
use crate::wire::{AskAroundIn, PlanIn, ReadReportsIn, ReportIn, SearchListingsIn, SkillIn};

// what a task is worked with
#[derive(Clone)]
pub struct TaskBackend<'a> {
    pub tables: TaskTables<'a>,
    pub batches: &'a dyn Batches,
    pub broker: &'a dyn Broker,
    pub skills: Arc<Skills>,
}

#[derive(Debug, thiserror::Error)]
pub enum WorkToolError {
    #[error("there is no tool called {0}")]
    Unknown(String),
    #[error("the call can't be read: {0}")]
    Json(#[from] serde_json::Error),
    #[error("what was typed doesn't read: {0}")]
    Text(String),
    #[error("there is no skill called {name}; the skills are {names}", names = names.join(", "))]
    UnknownSkill { name: String, names: Vec<String> },
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Plan(#[from] PlanError),
    #[error(transparent)]
    Report(#[from] ReportError),
    #[error(transparent)]
    Place(#[from] PlaceError),
    #[error(transparent)]
    Reports(#[from] ReadReportsError),
    #[error("{0}")]
    Watch(String),
}

// the tools of any agent that works tasks, whether it buys or finds something out
pub struct WorkTools<'a> {
    backend: TaskBackend<'a>,
}

impl<'a> WorkTools<'a> {
    pub fn new(backend: TaskBackend<'a>) -> Self {
        Self { backend }
    }

    pub fn tools() -> [Tool; 6] {
        [
            Tool::new(
                "search_listings",
                "Places a search for things on offer; you are woken when it is over. Give a name, and terms as an \
                 order's content.",
                SearchListingsIn::schema(),
            ),
            Tool::new(
                "ask_around",
                "Places a report order: what owners, testers and authorities say, on the web, Reddit, YouTube and \
                 the Telegram chats. You are woken when the reports are in. It costs more than all else you do: only \
                 for a brief that asks to find something out, never for a purchase.",
                AskAroundIn::schema(),
            ),
            Tool::new(
                "read_reports",
                "Reads the reports that came in for something you asked around about: what each source says, who \
                 said it, when and where.",
                ReadReportsIn::schema(),
            ),
            Tool::new(
                "plan",
                "Replaces your steps, shown in your live message: each text with todo, doing or done.",
                PlanIn::schema(),
            ),
            Tool::new(
                "report",
                "Tells the chat agent an answer, or a question only the person can answer. What a purchase comes to is \
                 told with advise.",
                ReportIn::schema(),
            ),
            Tool::new(
                "read_skill",
                "Reads a skill's page, by the name it was listed under, when the work calls for it.",
                SkillIn::schema(),
            ),
        ]
    }

    pub fn skill_index(&self) -> String {
        self.backend.skills.index()
    }

    pub async fn run(
        &self,
        task: TaskId,
        call: &ToolCall,
        now: OffsetDateTime,
    ) -> Result<String, WorkToolError> {
        let input = call.input().get();
        let TaskBackend {
            tables,
            batches,
            broker,
            skills,
        } = &self.backend;

        match call.name() {
            "search_listings" => {
                let ask = serde_json::from_str::<SearchListingsIn>(input)?;
                self.search(task, call.id(), &ask, now).await
            }
            "ask_around" => {
                let ask = serde_json::from_str::<AskAroundIn>(input)?;
                PlaceSearch::new(tables.searches, *batches, *broker)
                    .report(task, call.id(), ask.about(), &ask.questions(), now)
                    .await?;
                Ok(format!(
                    "Asked around about {}; you will be woken when the reports are in.",
                    ask.about()
                ))
            }
            "read_reports" => {
                let read = serde_json::from_str::<ReadReportsIn>(input)?;
                Ok(ReadReports::new(tables.searches).run(task, read.about()).await?)
            }
            "plan" => {
                let plan = serde_json::from_str::<PlanIn>(input)?;
                let plan = plan.plan().map_err(WorkToolError::Text)?;
                PlanTask::new(tables.tasks, *batches).run(task, plan).await?;
                Ok("Plan kept.".to_owned())
            }
            "report" => {
                let report = serde_json::from_str::<ReportIn>(input)?;
                let words = ReportBody::Words(report.words().to_owned());
                ReportTask::new(*tables, *batches).run(task, words, now).await?;
                Ok("Reported to the chat agent.".to_owned())
            }
            "read_skill" => {
                let skill = serde_json::from_str::<SkillIn>(input)?;
                let page = skills.page(skill.name());
                page.map(str::to_owned).ok_or_else(|| WorkToolError::UnknownSkill {
                    name: skill.name().to_owned(),
                    names: skills.names(),
                })
            }
            unknown => Err(WorkToolError::Unknown(unknown.to_owned())),
        }
    }

    // a watched task searches on its schedule, now for the first time
    async fn search(
        &self,
        id: TaskId,
        call_id: &str,
        ask: &SearchListingsIn,
        now: OffsetDateTime,
    ) -> Result<String, WorkToolError> {
        let TaskBackend {
            tables,
            batches,
            broker,
            ..
        } = &self.backend;
        let terms = ask.terms_json().map_err(|error| WorkToolError::Text(error.to_string()))?;

        let task = tables.tasks.find(id).await?;
        if !task.is_some_and(|task| task.wants_watch()) {
            PlaceSearch::new(tables.searches, *batches, *broker)
                .listings(id, call_id, ask.name(), &terms, now)
                .await?;

            return Ok(format!(
                "Started a search for \"{}\"; you will be woken when it is over.",
                ask.name()
            ));
        }

        PlaceWatch::new(tables.tasks, tables.schedules, *batches)
            .run(id, call_id, ask.name(), &terms)
            .await
            .map_err(|error| WorkToolError::Watch(error.to_string()))?;
        let settle = SettleWatches::new(
            *broker,
            tables.tasks,
            tables.schedules,
            tables.searches,
            *batches,
        );
        if let Err(error) = settle.run(now).await {
            warn!(%error, "a watched search waits to start");
        }

        Ok(format!(
            "Started a watched search for \"{}\"; it looks now and again on its schedule, and wakes you with what is new.",
            ask.name()
        ))
    }
}
