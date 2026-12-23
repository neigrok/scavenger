use std::sync::Arc;

use async_trait::async_trait;
use llm::conversation::{ServerTool, Tool, ToolCall, ToolOutcome, Toolbox};
use serde_json::json;
use shopper_actions::purchases::advise::{Advise, AdviseError};
use shopper_actions::purchases::check_finalists::{CheckFinalists, CheckFinalistsError};
use shopper_actions::purchases::checker::Checker;
use shopper_actions::purchases::critic::Critic;
use shopper_actions::purchases::note_kind::{NoteKind, NoteKindError};
use shopper_actions::purchases::note_seller_answers::{NoteSellerAnswers, NoteSellerAnswersError};
use shopper_actions::purchases::rank_offers::{RankOffers, RankOffersError};
use shopper_actions::purchases::read_offer::{ReadOffer, ReadOfferError};
use shopper_actions::purchases::read_offers::ReadOffers;
use shopper_actions::purchases::read_variables::ReadVariables;
use shopper_actions::purchases::set_criteria::{SetCriteria, SetCriteriaError};
use shopper_actions::repositories::{Batches, StoreError};
use shopper_actions::searches::place_search::PlaceSearch;
use shopper_actions::searches::read_reports::ReadReports;
use shopper_actions::sessions::SessionTables;
use shopper_actions::tasks::TaskTables;
use shopper_actions::tasks::plan::PlanTask;
use shopper_actions::tasks::report::ReportTask;
use shopper_actions::watches::place::PlaceWatch;
use shopper_actions::watches::settle::SettleWatches;
use shopper_domain::task::TaskId;
use shopper_domain::task_report::ReportBody;
use time::OffsetDateTime;
use tokio::sync::Mutex;
use tokio::time::Instant;
use tracing::warn;

use crate::budget::Budget;
use crate::purchase_wire::{
    AdviseIn, NoteKindIn, NoteSellerAnswersIn, PurchaseInError, RankOffersIn, ReadOffersIn,
    SetCriteriaIn,
};
use crate::skills::Skills;
use crate::wire::{
    AskAroundIn, PlanIn, ReadOfferIn, ReadReportsIn, ReportIn, SearchListingsIn, SkillIn,
};

#[derive(Clone)]
pub struct TaskBackend<'a> {
    pub tables: TaskTables<'a>,
    pub batches: &'a dyn Batches,
    pub broker: &'a dyn counterparty::placing::port::Broker,
    pub checker: &'a dyn Checker,
    pub critic: &'a dyn Critic,
    pub skills: Arc<Skills>,
    pub sessions: SessionTables<'a>,
}

pub struct TaskTools<'a> {
    tables: TaskTables<'a>,
    batches: &'a dyn Batches,
    broker: &'a dyn counterparty::placing::port::Broker,
    checker: &'a dyn Checker,
    critic: &'a dyn Critic,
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
            broker,
            checker,
            critic,
            skills,
            sessions,
        } = backend;
        let tools = vec![
            Tool::new(
                "search_listings",
                "Places a search for things on offer; you are woken when it is over. Give a name, and terms as an \
                 order's content.",
                SearchListingsIn::schema(),
            ),
            Tool::new(
                "read_variables",
                "Lists what the offers found say of themselves: each variable, how many say it and what, with how far \
                 each source has looked. Criteria are written in these names.",
                json!({ "type": "object", "properties": {}, "additionalProperties": false }),
            ),
            Tool::new(
                "read_offers",
                "Shows the offers found as a table: those that hold the conditions you give, sorted, with the \
                 variables you ask for beside each title.",
                ReadOffersIn::schema(),
            ),
            Tool::new(
                "read_offer",
                "Reads one offer whole: all that is known of it and whose word each thing is, and its seller's own text.",
                ReadOfferIn::schema(),
            ),
            Tool::new(
                "set_criteria",
                "Says what decides the purchase, in place of what did before: the limits, the wishes with their \
                 weights and scales, how prices are read, and how good is good enough. A sceptic reads it against \
                 all they said, and you are told what it leaves out.",
                SetCriteriaIn::schema(),
            ),
            Tool::new(
                "note_kind",
                "Keeps what you looked up of a model, a trim or a generation, each fact with the page it is from. It \
                 is then known of every offer it covers, in this purchase and later ones. A fact noted again replaces \
                 what was noted before.",
                NoteKindIn::schema(),
            ),
            Tool::new(
                "note_seller_answers",
                "Keeps what the seller of one offer answered their person, as you were told of it: it stands over what \
                 the ad says, and every offer is ranked anew.",
                NoteSellerAnswersIn::schema(),
            ),
            Tool::new(
                "rank_offers",
                "Judges every offer found by the criteria: the leading twelve with what each scores on, what keeps the \
                 rest out, which kinds may lead yet once they are looked up, and what the lead rests on.",
                RankOffersIn::schema(),
            ),
            Tool::new(
                "check_finalists",
                "Has the leading offers read whole by a sceptical reader, who corrects what is believed of them by \
                 their own words, and ranks them anew. Those read before are not read again. The criteria are read \
                 again as well, beside what leads by them.",
                json!({ "type": "object", "properties": {}, "additionalProperties": false }),
            ),
            Tool::new(
                "advise",
                "Reports what the purchase comes to: the offer the ranking leads with and at most one beside it, or \
                 that nothing is good enough yet. The figures are filled in for you.",
                AdviseIn::schema(),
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
                "Tells the chat agent an answer, or a question only the person can answer. What a purchase comes to is \
                 told with advise.",
                ReportIn::schema(),
            ),
            Tool::new(
                "read_skill",
                "Reads a skill's page, by the name it was listed under, when the work calls for it.",
                SkillIn::schema(),
            ),
        ];
        let server_tools = vec![ServerTool::web_search(20), ServerTool::web_fetch(12)];

        Self {
            tables,
            batches,
            broker,
            checker,
            critic,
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
    #[error(transparent)]
    Criteria(#[from] SetCriteriaError),
    #[error("{0}")]
    Plan(#[from] shopper_actions::tasks::plan::PlanError),
    #[error("{0}")]
    Report(#[from] shopper_actions::tasks::report::ReportError),
    #[error("{0}")]
    Place(#[from] shopper_actions::searches::place_search::PlaceError),
    #[error("{0}")]
    Watch(String),
    #[error("{0}")]
    Reports(#[from] shopper_actions::searches::read_reports::ReadReportsError),
    #[error("{0}")]
    Purchase(#[from] PurchaseInError),
    #[error("{0}")]
    Offer(#[from] ReadOfferError),
    #[error("{0}")]
    Kind(#[from] NoteKindError),
    #[error("{0}")]
    SellerAnswers(#[from] NoteSellerAnswersError),
    #[error("{0}")]
    Rank(#[from] RankOffersError),
    #[error("{0}")]
    Check(#[from] CheckFinalistsError),
    #[error("{0}")]
    Advise(#[from] AdviseError),
    #[error("there is no skill called {name}; the skills are {names}", names = names.join(", "))]
    UnknownSkill { name: String, names: Vec<String> },
}

impl TaskTurnTools<'_> {
    // near the end of its budget what is still open is told with the advice rather than settled
    async fn run(
        &self,
        call: &ToolCall,
        is_due: bool,
        now: OffsetDateTime,
    ) -> Result<String, ToolError> {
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

                if watched {
                    return Ok(format!(
                        "Started a watched search for \"{}\"; it looks now and again on its schedule, and wakes you with what is new.",
                        ask.name()
                    ));
                }

                Ok(format!(
                    "Started a search for \"{}\"; you will be woken when it is over.",
                    ask.name()
                ))
            }
            "read_variables" => Ok(ReadVariables::new(tables).run(self.task).await?),
            "read_offers" => {
                let read = serde_json::from_str::<ReadOffersIn>(input)?;
                Ok(ReadOffers::new(tables).run(self.task, &read.query()?).await?)
            }
            "read_offer" => {
                let read = serde_json::from_str::<ReadOfferIn>(input)?;
                Ok(ReadOffer::new(tables, self.tools.broker).run(self.task, read.number()).await?)
            }
            "set_criteria" => {
                let set = serde_json::from_str::<SetCriteriaIn>(input)?;
                Ok(
                    SetCriteria::new(tables, self.tools.sessions, self.tools.critic, batches)
                        .run(self.task, set.criteria()?)
                        .await?,
                )
            }
            "note_kind" => {
                let note = serde_json::from_str::<NoteKindIn>(input)?;
                Ok(NoteKind::new(tables, self.tools.sessions, batches)
                    .run(self.task, note.kind()?)
                    .await?)
            }
            "note_seller_answers" => {
                let note = serde_json::from_str::<NoteSellerAnswersIn>(input)?;
                Ok(NoteSellerAnswers::new(tables, self.tools.sessions, batches)
                    .run(self.task, note.listing(), note.answers(self.task, now))
                    .await?)
            }
            "rank_offers" => {
                let rank = serde_json::from_str::<RankOffersIn>(input)?;
                Ok(RankOffers::new(tables).run(self.task, &rank.explain()).await?)
            }
            "check_finalists" => {
                let check = CheckFinalists::new(
                    tables,
                    self.tools.sessions,
                    self.tools.broker,
                    self.tools.checker,
                    self.tools.critic,
                    batches,
                );
                Ok(check.run(self.task, now).await?)
            }
            "advise" => {
                let advise = serde_json::from_str::<AdviseIn>(input)?;
                let draft = advise.draft()?;
                Advise::new(tables, batches).run(self.task, &draft, is_due, now).await?;
                Ok("Advised: the chat agent is told.".to_owned())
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

        let is_due = budget.is_nearly_over(now);
        match self.run(call, is_due, now).await {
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
                | error @ ToolError::Text(_)
                | error @ ToolError::Purchase(_),
            ) => ToolOutcome::Failed(error.to_string()),
            Err(error) => {
                warn!(tool = call.name(), %error, "a task's tool call failed");
                ToolOutcome::Failed(error.to_string())
            }
        }
    }
}
