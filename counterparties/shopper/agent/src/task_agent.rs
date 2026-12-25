use std::time::Duration;

use async_trait::async_trait;
use llm::conversation::{Journal, Talk};
use shopper_actions::agent::{AgentError, Said, TurnFailure};
use shopper_actions::sessions::journal::restored;
use shopper_actions::tasks::read_task::TaskReading;
use shopper_actions::tasks::task_agent::{TaskAgent, TaskTurn};
use shopper_domain::entry::Entry;
use shopper_domain::people::Person;

use crate::budget::Budget;
use crate::recap;
use crate::session_talk::SessionTalk;
use crate::toolset::{Toolset, TurnTools};

// works tasks by whatever toolset it is given
pub struct LlmTask<'a> {
    talk: SessionTalk,
    toolset: &'a dyn Toolset,
}

impl<'a> LlmTask<'a> {
    const MOST_TIME: Duration = Duration::from_secs(3600);

    pub fn new(talk: Talk, toolset: &'a dyn Toolset, model: &str, effort: &str) -> Self {
        let talk = SessionTalk::new(
            talk,
            Self::MOST_TIME,
            toolset.instructions(),
            &toolset.skill_index(),
            toolset.tools(),
            toolset.server_tools(),
            model,
            effort,
        );

        Self { talk, toolset }
    }
}

#[async_trait]
impl TaskAgent for LlmTask<'_> {
    fn edition(&self) -> &str {
        self.talk.edition()
    }

    fn recap(&self, person: &Person, reading: &TaskReading, entries: &[Entry]) -> String {
        recap::task(person, reading, entries)
    }

    async fn answer(
        &self,
        turn: &TaskTurn<'_>,
        journal: &dyn Journal,
    ) -> Result<Said, TurnFailure> {
        let messages =
            restored(turn.entries()).map_err(|error| AgentError::new(&error.to_string()))?;
        let budget = Budget::new(turn.task(), &messages, self.toolset.most_calls());
        let toolbox = TurnTools::new(self.toolset, turn.task().id(), budget, turn.now());

        let (_, words) = self.talk.take(messages, &toolbox, journal, self.talk.until()).await?;

        Ok(Said::new(&words))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, VecDeque};
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use counterparty::placing::ids::ClientId;
    use counterparty::placing::port::Connection;
    use counterparty::placing::testing::FakeBroker;
    use llm::conversation::{
        Block, Calls, Conversation, JournalError, Message, Reply, ServerTool, Talker, Tool,
        ToolCall,
    };
    use llm::{Llm, LlmError, Prompt};
    use serde_json::json;
    use serde_json::value::RawValue;
    use shopper_actions::repositories::{Batches, TaskRepository};
    use shopper_actions::tasks::task_agent::TaskAgent;
    use shopper_actions::testing::FakeErrands;
    use shopper_domain::batch::{Batch, Write};
    use shopper_domain::buying::offer::{Currency, Money, Offer};
    use shopper_domain::buying::value::Number;
    use shopper_domain::entry::{Entry, EntryNumber, EntryRole};
    use shopper_domain::listing::{FindingPlace, ItemId, Listing, ListingNumber};
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::people::{Person, TelegramId};
    use shopper_domain::search::{CounterpartyId, OrderId};
    use shopper_domain::session::{Session, SessionId};
    use shopper_domain::task::{PlanMark, Task, TaskId, TaskState};
    use time::macros::datetime;

    use super::*;
    use crate::llm_checker::LlmChecker;
    use crate::llm_critic::LlmCritic;
    use crate::ranking_tools::RankingTools;
    use crate::skills::Skills;
    use crate::work_tools::TaskBackend;

    struct Scripted {
        replies: Mutex<VecDeque<Result<Reply, LlmError>>>,
    }

    #[async_trait]
    impl Talker for Scripted {
        async fn reply(
            &self,
            _: &Conversation,
            _: &[Tool],
            _: &[ServerTool],
            _: Calls,
        ) -> Result<Reply, LlmError> {
            self.replies.lock().unwrap().pop_front().unwrap()
        }
    }

    struct NullJournal;

    #[async_trait]
    impl Journal for NullJournal {
        async fn keep(&self, _: &Message) -> Result<(), JournalError> {
            Ok(())
        }
    }

    struct Answers(&'static str);

    #[async_trait]
    impl Llm for Answers {
        async fn answer(&self, _: &Prompt) -> Result<String, LlmError> {
            Ok(self.0.to_owned())
        }
    }

    fn raw(json: &str) -> Box<RawValue> {
        RawValue::from_string(json.to_owned()).unwrap()
    }

    #[tokio::test]
    async fn a_task_that_buys_plans_sets_criteria_has_the_lead_read_whole_and_advises_it() {
        let store = FakeErrands::new();
        let folder = tempfile::tempdir().unwrap();
        let skills = Arc::new(Skills::load(folder.path()).unwrap());
        let connection = Connection::new(
            "http://broker.test/".parse().unwrap(),
            ClientId::new("shopper".to_owned()),
        );
        let broker = FakeBroker::new(connection, Vec::new());
        let john = Person::new("John Doe", TelegramId::new(100));
        let asked = MessageId::new(TelegramId::new(1), john.telegram(), MessageNumber::new(4));
        let task = Task::new(
            TaskId::new(uuid::Uuid::from_u128(1)),
            john.telegram(),
            "A car",
            "Under 80k",
            asked,
        );
        let session = Session::new_task(
            SessionId::task(task.id().uuid()),
            john.telegram(),
            "edition",
        );

        let shop = CounterpartyId::new("big-shop");
        let place = FindingPlace::new(OrderId::new(uuid::Uuid::from_u128(2)), 1);
        let price = Money::new(Number::new(60000.0), Currency::new("AED"));
        let camry = Listing::new(
            task.id(),
            ListingNumber::new(1),
            ItemId::found(&shop, None, place),
            shop,
            place,
            "Camry 2019",
            None,
        )
        .with_offer(Offer::new(Some(price), BTreeMap::new()));
        let mut batch = Batch::new();
        batch.write(Write::NewTask(task.clone()));
        batch.write(Write::Listing(camry));
        store.commit(&batch).await.unwrap();

        let blocks = json!([{ "type": "text", "text": "Under 80k" }]).to_string();
        let entries = vec![Entry::new(
            session.id(),
            1,
            EntryNumber::new(1),
            EntryRole::User,
            &blocks,
        )];
        let calls = [
            ToolCall::new(
                "c1",
                "plan",
                raw(r#"{"steps":[{"text":"Look for Camrys","mark":"done"}]}"#),
            ),
            ToolCall::new(
                "c2",
                "set_criteria",
                raw(
                    r#"{"currency":"AED","limits":[],"wishes":[{"concern":"cost","variable":"price","weight":10,"nothing":80000,"full":40000,"name":"price","why":"to spend less"}],"alike":["kind"],"price_drivers":[],"yearly_costs":[],"held_years":1,"bar":50,"set_aside":[{"variable":"harm","why":"-"},{"variable":"failure","why":"-"},{"variable":"fit","why":"-"},{"variable":"parting","why":"-"},{"variable":"past","why":"-"}]}"#,
                ),
            ),
            ToolCall::new("c3", "check_finalists", raw("{}")),
            ToolCall::new(
                "c4",
                "advise",
                raw(
                    r#"{"words":"Take the Camry.","lead":{"listing":1,"name":"Camry 2019","speaks_for":["It is cheap"],"to_ask":["For more photos"]}}"#,
                ),
            ),
        ];
        let reply = Ok(Reply::new(calls.iter().cloned().map(Block::Call).collect()));
        let talk = Talk::new(
            Box::new(Scripted {
                replies: Mutex::new(VecDeque::from([
                    reply,
                    Ok(Reply::new(vec![Block::Text("Done.".to_owned())])),
                ])),
            }),
            20,
        );
        let one_doubt = Answers(r#"{"corrections":[],"doubts":["Only one photo"]}"#);
        let nothing_left_out = Answers(r#"{"omissions":[]}"#);
        let checker = LlmChecker::new(&one_doubt);
        let critic = LlmCritic::new(&nothing_left_out);
        let backend = TaskBackend {
            tables: store.tables(),
            batches: &store,
            broker: &broker,
            skills,
        };
        let sessions =
            shopper_actions::sessions::SessionTables::new(&store, &store, &store, &store);
        let tools = RankingTools::new(backend, sessions, &checker, &critic);
        let agent = LlmTask::new(talk, &tools, "claude-opus-5-6", "medium");
        let turn = TaskTurn::new(&task, &session, &entries, datetime!(2026-12-22 10:00 UTC));

        let said = agent.answer(&turn, &NullJournal).await.unwrap();

        assert_eq!(said.words(), "Done.");
        let kept = TaskRepository::find(&store, task.id()).await.unwrap().unwrap();
        assert_eq!(kept.state(), TaskState::Reported);
        assert_eq!(kept.plan().steps()[0].mark(), PlanMark::Done);
        let reports = store.reports().await;
        assert_eq!(reports.len(), 1);
        let advice = reports[0].body().advice().unwrap();
        let lead = advice.offers()[0];
        assert_eq!(advice.words(), "Take the Camry.");
        assert_eq!((lead.name(), lead.score().value()), ("Camry 2019", 50));
        assert_eq!(lead.place().doubts(), ["Only one photo"]);

        let notices = store.notices().await;
        assert_eq!(notices.len(), 1);
        assert_eq!(
            notices[0].kind(),
            shopper_domain::notice::NoticeKind::TaskReport
        );
    }
}
