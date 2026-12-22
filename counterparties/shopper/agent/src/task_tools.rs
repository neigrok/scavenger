use std::sync::Arc;

use async_trait::async_trait;
use llm::conversation::{ServerTool, Tool, ToolCall, ToolOutcome, Toolbox};
use shopper_actions::repositories::{Batches, MarketRepository, StoreError};
use shopper_actions::searches::place_search::PlaceSearch;
use shopper_actions::searches::read_listings::ReadListings;
use shopper_actions::searches::read_market::{MarketRead, ReadMarket};
use shopper_actions::searches::read_reports::ReadReports;
use shopper_actions::sessions::SessionTables;
use shopper_actions::tasks::TaskTables;
use shopper_actions::tasks::plan::PlanTask;
use shopper_actions::tasks::report::ReportTask;
use shopper_actions::tasks::report_picks::ReportPicks;
use shopper_actions::watches::place::PlaceWatch;
use shopper_actions::watches::settle::SettleWatches;
use shopper_domain::task::TaskId;
use shopper_domain::task_report::ReportBody;
use time::OffsetDateTime;
use tokio::sync::Mutex;
use tokio::time::Instant;
use tracing::warn;

use crate::budget::Budget;
use crate::skills::Skills;
use crate::wire::{
    AskAroundIn, PlanIn, ReadListingIn, ReadListingsIn, ReadMarketIn, ReadReportsIn, ReportIn,
    SearchListingsIn, SkillIn,
};

#[derive(Clone)]
pub struct TaskBackend<'a> {
    pub tables: TaskTables<'a>,
    pub batches: &'a dyn Batches,
    pub markets: &'a dyn MarketRepository,
    pub broker: &'a dyn counterparty::placing::port::Broker,
    pub skills: Arc<Skills>,
    pub sessions: SessionTables<'a>,
}

pub struct TaskTools<'a> {
    tables: TaskTables<'a>,
    batches: &'a dyn Batches,
    markets: &'a dyn MarketRepository,
    broker: &'a dyn counterparty::placing::port::Broker,
    skills: Arc<Skills>,
    sessions: SessionTables<'a>,
    tools: Vec<Tool>,
    server_tools: Vec<ServerTool>,
}

impl<'a> TaskTools<'a> {
    pub fn new(backend: TaskBackend<'a>) -> Self {
        let TaskBackend {
            tables,
            batches,
            markets,
            broker,
            skills,
            sessions,
        } = backend;
        let tools = vec![
            Tool::new(
                "search_listings",
                "Places a search for things on offer; you are woken when it is over. Give a name, terms as an \
                 order's content, and a segment where such things are sold by many, whose market is then read \
                 beside the search.",
                SearchListingsIn::schema(),
            ),
            Tool::new(
                "read_listings",
                "Reads the listings found for this task, a page at a time: number, title, price, where, first words.",
                ReadListingsIn::schema(),
            ),
            Tool::new(
                "read_listing",
                "Reads one listing whole, as its seller wrote it.",
                ReadListingIn::schema(),
            ),
            Tool::new(
                "read_market",
                "Reads a segment's market now if a counterparty told it within a week; otherwise asks for it, and \
                 you are woken when it is told.",
                ReadMarketIn::schema(),
            ),
            Tool::new(
                "ask_around",
                "Places a report order: what owners, testers and authorities say, on the web, Reddit, YouTube and \
                 the Telegram chats. You are woken when the reports are in.",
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
                "Tells the chat agent what you found: an answer, a question only the person can answer, or what \
                 was found and why nothing would do.",
                ReportIn::schema(),
            ),
            Tool::new(
                "read_skill",
                "Reads a skill's page, by the name it was listed under, when the work calls for it.",
                SkillIn::schema(),
            ),
            Tool::new(
                "report_picks",
                "Reports the few listings worth choosing between, at most five best first, each judged on every need the brief names; the shopper works out the score and refuses a pick that fails a safety need.",
                crate::wire::ReportPicksIn::schema(),
            ),
        ];
        let server_tools = vec![ServerTool::web_search(10), ServerTool::web_fetch(6)];

        Self {
            tables,
            batches,
            markets,
            broker,
            skills,
            sessions,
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

    pub fn for_turn(&self, task: TaskId, budget: Budget, now: OffsetDateTime) -> TaskTurnTools<'_> {
        TaskTurnTools {
            task,
            now,
            began: Instant::now(),
            budget: Mutex::new(budget),
            tools: self,
        }
    }
}

pub struct TaskTurnTools<'a> {
    task: TaskId,
    now: OffsetDateTime,
    began: Instant,
    budget: Mutex<Budget>,
    tools: &'a TaskTools<'a>,
}

#[derive(Debug, thiserror::Error)]
enum ToolError {
    #[error("there is no tool called {0}")]
    Unknown(String),
    #[error("the call can't be read: {0}")]
    Json(#[from] serde_json::Error),
    #[error("what was typed doesn't read: {0}")]
    Text(String),
    #[error("{0}")]
    Store(#[from] StoreError),
    #[error("{0}")]
    Plan(#[from] shopper_actions::tasks::plan::PlanError),
    #[error("{0}")]
    Report(#[from] shopper_actions::tasks::report::ReportError),
    #[error("{0}")]
    ReportPicks(#[from] shopper_actions::tasks::report_picks::ReportPicksError),
    #[error("{0}")]
    Place(#[from] shopper_actions::searches::place_search::PlaceError),
    #[error("{0}")]
    Watch(String),
    #[error("{0}")]
    Read(#[from] shopper_actions::searches::read_listings::ReadError),
    #[error("{0}")]
    Reports(#[from] shopper_actions::searches::read_reports::ReadReportsError),
    #[error("{0}")]
    Market(#[from] shopper_actions::searches::read_market::ReadMarketError),
    #[error("there is no skill called {name}; the skills are {names}", names = names.join(", "))]
    UnknownSkill { name: String, names: Vec<String> },
}

impl TaskTurnTools<'_> {
    async fn run(&self, call: &ToolCall, now: OffsetDateTime) -> Result<String, ToolError> {
        let input = call.input().get();
        let tables = self.tools.tables;
        let batches = self.tools.batches;

        match call.name() {
            "search_listings" => {
                let ask = serde_json::from_str::<SearchListingsIn>(input)?;
                let terms = ask.terms_json().map_err(|error| ToolError::Text(error.to_string()))?;
                let task = tables.tasks.find(self.task).await?;
                let watched = task.is_some_and(|task| task.wants_watch());
                if watched {
                    PlaceWatch::new(tables.tasks, tables.schedules, batches)
                        .run(self.task, call.id(), ask.name(), &terms)
                        .await
                        .map_err(|error| ToolError::Watch(error.to_string()))?;
                    if let Err(error) = SettleWatches::new(
                        self.tools.broker,
                        tables.tasks,
                        tables.schedules,
                        tables.searches,
                        batches,
                    )
                    .run(now)
                    .await
                    {
                        warn!(%error, "a watched search waits to start");
                    }
                } else {
                    PlaceSearch::new(tables.searches, batches, self.tools.broker)
                        .listings(self.task, call.id(), ask.name(), &terms, now)
                        .await?;
                }
                let mut answer = if watched {
                    format!(
                        "Started a watched search for \"{}\"; it looks now and again on its schedule, and wakes you with what is new.",
                        ask.name()
                    )
                } else {
                    format!(
                        "Started a search for \"{}\"; you will be woken when it is over.",
                        ask.name()
                    )
                };
                if let Some(segment) =
                    ask.segment_json().map_err(|error| ToolError::Text(error.to_string()))?
                {
                    let market =
                        ReadMarket::new(tables, self.tools.markets, batches, self.tools.broker)
                            .run(self.task, &format!("{}:market", call.id()), &segment, now)
                            .await?;
                    match market {
                        MarketRead::Told(text) => {
                            answer.push_str(&format!("\n\nThe market is known:\n{text}"));
                        }
                        MarketRead::Asked(_) => {
                            answer.push_str("\nIts market is being read too; you will be woken when it is told.");
                        }
                    }
                }
                Ok(answer)
            }
            "read_listings" => {
                let read = serde_json::from_str::<ReadListingsIn>(input)?;
                let page = ReadListings::new(tables, self.tools.broker)
                    .page(self.task, read.page())
                    .await?;
                Ok(page)
            }
            "read_listing" => {
                let read = serde_json::from_str::<ReadListingIn>(input)?;
                Ok(ReadListings::new(tables, self.tools.broker)
                    .one(self.task, read.number())
                    .await?)
            }
            "read_market" => {
                let read = serde_json::from_str::<ReadMarketIn>(input)?;
                let segment =
                    read.segment_json().map_err(|error| ToolError::Text(error.to_string()))?;
                match ReadMarket::new(tables, self.tools.markets, batches, self.tools.broker)
                    .run(self.task, call.id(), &segment, now)
                    .await?
                {
                    MarketRead::Told(text) => Ok(text),
                    MarketRead::Asked(_) => Ok(format!(
                        "The market of {segment} is being asked for; you will be woken when it is told."
                    )),
                }
            }
            "ask_around" => {
                let ask = serde_json::from_str::<AskAroundIn>(input)?;
                PlaceSearch::new(tables.searches, batches, self.tools.broker)
                    .report(self.task, call.id(), ask.about(), &ask.questions(), now)
                    .await?;
                Ok(format!(
                    "Asked around about {}; you will be woken when the reports are in.",
                    ask.about()
                ))
            }
            "read_reports" => {
                let read = serde_json::from_str::<ReadReportsIn>(input)?;
                Ok(ReadReports::new(tables.searches).run(self.task, read.about()).await?)
            }
            "plan" => {
                let plan = serde_json::from_str::<PlanIn>(input)?;
                let plan = plan.plan().map_err(ToolError::Text)?;
                PlanTask::new(tables.tasks, batches).run(self.task, plan).await?;
                Ok("Plan kept.".to_owned())
            }
            "report" => {
                let report = serde_json::from_str::<ReportIn>(input)?;
                ReportTask::new(tables, batches)
                    .run(self.task, ReportBody::Words(report.words().to_owned()), now)
                    .await?;
                Ok("Reported to the chat agent.".to_owned())
            }
            "report_picks" => {
                let input = serde_json::from_str::<crate::wire::ReportPicksIn>(input)?;
                let proposal = input.proposal().map_err(ToolError::Text)?;
                ReportPicks::new(tables, self.tools.sessions, batches)
                    .run(self.task, proposal, now)
                    .await?;
                Ok("Reported the picks to the chat agent.".to_owned())
            }
            "read_skill" => {
                let skill = serde_json::from_str::<SkillIn>(input)?;
                match self.tools.skills.page(skill.name()) {
                    Some(page) => Ok(page.to_owned()),
                    None => Err(ToolError::UnknownSkill {
                        name: skill.name().to_owned(),
                        names: self.tools.skills.names(),
                    }),
                }
            }
            unknown => Err(ToolError::Unknown(unknown.to_owned())),
        }
    }
}

#[async_trait]
impl Toolbox for TaskTurnTools<'_> {
    fn tools(&self) -> &[Tool] {
        self.tools.tools()
    }

    fn server_tools(&self) -> &[ServerTool] {
        self.tools.server_tools()
    }

    async fn answer(&self, call: &ToolCall) -> ToolOutcome {
        let now = self.now + self.began.elapsed();
        let mut budget = self.budget.lock().await;
        if Budget::is_counted(call.name())
            && let Err(spent) = budget.spend(now)
        {
            return ToolOutcome::Failed(spent);
        }

        match self.run(call, now).await {
            Ok(answer) if Budget::is_report(call.name()) => {
                budget.reported();
                ToolOutcome::Done(answer)
            }
            Ok(answer) => match budget.warning(self.now + self.began.elapsed()) {
                Some(warning) => ToolOutcome::Done(format!("{answer}\n\n{warning}")),
                None => ToolOutcome::Done(answer),
            },
            Err(
                error @ ToolError::Unknown(_)
                | error @ ToolError::Json(_)
                | error @ ToolError::Text(_),
            ) => ToolOutcome::Failed(error.to_string()),
            Err(error) => {
                warn!(tool = call.name(), %error, "a task's tool call failed");
                ToolOutcome::Failed(error.to_string())
            }
        }
    }
}
