use async_trait::async_trait;
use llm::conversation::{ServerTool, Tool, ToolCall, ToolOutcome};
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
use shopper_actions::repositories::StoreError;
use shopper_actions::searches::place_search::PlaceSearch;
use shopper_actions::searches::read_reports::ReadReports;
use shopper_actions::sessions::SessionTables;
use shopper_domain::task::TaskId;
use time::OffsetDateTime;
use tracing::warn;

use crate::purchase_wire::{
    AdviseIn, NoteKindIn, NoteSellerAnswersIn, PurchaseInError, RankOffersIn, ReadOffersIn,
    SetCriteriaIn,
};
use crate::toolset::Toolset;
use crate::wire::{AskAroundIn, ReadOfferIn, ReadReportsIn};
use crate::work_tools::{TaskBackend, WorkToolError, WorkTools};

// the tools of an agent that finds out what decides a purchase and what is true of the offers, and leaves the choice to
// a ranking of them
pub struct RankingTools<'a> {
    backend: TaskBackend<'a>,
    work: WorkTools<'a>,
    sessions: SessionTables<'a>,
    checker: &'a dyn Checker,
    critic: &'a dyn Critic,
    tools: Vec<Tool>,
    server_tools: Vec<ServerTool>,
}

impl<'a> RankingTools<'a> {
    pub fn new(
        backend: TaskBackend<'a>,
        sessions: SessionTables<'a>,
        checker: &'a dyn Checker,
        critic: &'a dyn Critic,
    ) -> Self {
        let own = [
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
        ];

        Self {
            work: WorkTools::new(backend.clone()),
            backend,
            sessions,
            checker,
            critic,
            tools: WorkTools::tools().into_iter().chain(own).collect(),
            server_tools: vec![ServerTool::web_search(20), ServerTool::web_fetch(12)],
        }
    }

    async fn answer(
        &self,
        task: TaskId,
        call: &ToolCall,
        is_due: bool,
        now: OffsetDateTime,
    ) -> Result<String, ToolError> {
        let input = call.input().get();
        let tables = self.backend.tables;
        let batches = self.backend.batches;

        match call.name() {
            "read_variables" => Ok(ReadVariables::new(tables).run(task).await?),
            "read_offers" => {
                let read = serde_json::from_str::<ReadOffersIn>(input)?;
                Ok(ReadOffers::new(tables).run(task, &read.query()?).await?)
            }
            "read_offer" => {
                let read = serde_json::from_str::<ReadOfferIn>(input)?;
                Ok(ReadOffer::new(tables, self.backend.broker).run(task, read.number()).await?)
            }
            "set_criteria" => {
                let set = serde_json::from_str::<SetCriteriaIn>(input)?;
                Ok(
                    SetCriteria::new(tables, self.sessions, self.critic, batches)
                        .run(task, set.criteria()?)
                        .await?,
                )
            }
            "note_kind" => {
                let note = serde_json::from_str::<NoteKindIn>(input)?;
                Ok(NoteKind::new(tables, self.sessions, batches).run(task, note.kind()?).await?)
            }
            "note_seller_answers" => {
                let note = serde_json::from_str::<NoteSellerAnswersIn>(input)?;
                Ok(NoteSellerAnswers::new(tables, self.sessions, batches)
                    .run(task, note.listing(), note.answers(task, now))
                    .await?)
            }
            "rank_offers" => {
                let rank = serde_json::from_str::<RankOffersIn>(input)?;
                Ok(RankOffers::new(tables).run(task, &rank.explain()).await?)
            }
            "check_finalists" => {
                let check = CheckFinalists::new(
                    tables,
                    self.sessions,
                    self.backend.broker,
                    self.checker,
                    self.critic,
                    batches,
                );
                Ok(check.run(task, now).await?)
            }
            "advise" => {
                let advise = serde_json::from_str::<AdviseIn>(input)?;
                let draft = advise.draft()?;
                Advise::new(tables, batches).run(task, &draft, is_due, now).await?;
                Ok("Advised: the chat agent is told.".to_owned())
            }
            "ask_around" => {
                let ask = serde_json::from_str::<AskAroundIn>(input)?;
                PlaceSearch::new(tables.searches, batches, self.backend.broker)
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
            _ => Ok(self.work.run(task, call, now).await?),
        }
    }
}

#[derive(Debug, thiserror::Error)]
enum ToolError {
    #[error("the call can't be read: {0}")]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Work(#[from] WorkToolError),
    #[error("{0}")]
    Store(#[from] StoreError),
    #[error(transparent)]
    Criteria(#[from] SetCriteriaError),
    #[error("{0}")]
    Place(#[from] shopper_actions::searches::place_search::PlaceError),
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
}

#[async_trait]
impl Toolset for RankingTools<'_> {
    fn instructions(&self) -> &'static str {
        include_str!("ranking.md")
    }

    fn most_calls(&self) -> usize {
        150
    }

    fn tools(&self) -> &[Tool] {
        &self.tools
    }

    fn server_tools(&self) -> &[ServerTool] {
        &self.server_tools
    }

    fn skill_index(&self) -> String {
        self.work.skill_index()
    }

    async fn run(
        &self,
        task: TaskId,
        call: &ToolCall,
        is_due: bool,
        now: OffsetDateTime,
    ) -> ToolOutcome {
        match self.answer(task, call, is_due, now).await {
            Ok(answer) => ToolOutcome::Done(answer),
            Err(error) => {
                warn!(tool = call.name(), %error, "a task's tool call failed");
                ToolOutcome::Failed(error.to_string())
            }
        }
    }
}
