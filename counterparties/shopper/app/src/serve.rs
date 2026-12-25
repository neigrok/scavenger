use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use counterparty::placing::http_broker::{HttpBroker, Token};
use counterparty::placing::ids::ClientId;
use counterparty::placing::port::Connection;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, join_all};
use llm::claude::{Claude, Config};
use llm::conversation::Talk;
use operator::maintenance::MaintenanceOperator;
use shopper_actions::answers::send_answers::SendAnswers;
use shopper_actions::buttons::press_button::PressButton;
use shopper_actions::messages::hear::Hear;
use shopper_actions::people::ask_about_waiting::AskAboutWaiting;
use shopper_actions::people::judge_access::JudgeAccess;
use shopper_actions::people::let_in_listed::LetInListed;
use shopper_actions::purchases::PurchaseTables;
use shopper_actions::sessions::SessionTables;
use shopper_actions::sessions::chat_agent::ChatAgent;
use shopper_actions::sessions::take_turn::TakeTurn;
use shopper_actions::tasks::TaskTables;
use shopper_actions::tasks::start_task::Buyers;
use shopper_actions::tasks::task_agent::{TaskAgent, TaskAgents};
use shopper_agent::chat_agent::LlmChat;
use shopper_agent::chat_tools::ChatBackend;
use shopper_agent::choosing_tools::ChoosingTools;
use shopper_agent::llm_checker::LlmChecker;
use shopper_agent::llm_critic::LlmCritic;
use shopper_agent::ranking_tools::RankingTools;
use shopper_agent::skills::Skills;
use shopper_agent::task_agent::LlmTask;
use shopper_agent::work_tools::TaskBackend;
use shopper_chat::telegram::{TelegramChat, TelegramInbox};
use shopper_store::Database;
use shopper_store::offer_sheets::OfferSheets;
use telegram_bot::bot::Bot;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::info;

use crate::answer::Answering;
use crate::config::Settings;
use crate::error::Error;
use crate::listen::listen;
use crate::owner::OperatorOwner;
use crate::people::{Turns, ask_about_waiting, judge, serve_people};
use crate::tasks::TaskScheduler;
use crate::timing::{Bell, SystemClock};

const FALLBACK: &str = "claude-sonnet-5-6";
const MOST_CALLS: usize = 20;
const TASK_MOST_CALLS: usize = 60;
const TASK_WORKERS: usize = 4;
const LONGEST_QUERY: Duration = Duration::from_secs(5);
// an ad is read against what is known of it: there is little to think over, and several are read at a time
const CHECK_EFFORT: &str = "low";
// a need left out costs the whole purchase, and takes more thought to see than what an ad says
const CRITIC_EFFORT: &str = "medium";
// the most a reply may come to, thinking included: a task writes whole criteria and dozens of facts in one
const TOKENS: u32 = 8000;
const TASK_TOKENS: u32 = 20_000;

pub async fn run(settings: &Settings, operator: &MaintenanceOperator) -> Result<(), Error> {
    let listed = settings.people()?;
    let token = settings.bot_token()?;
    let account = settings.bot_account()?;
    let llm_key = settings.llm_key()?;
    let chat_model = settings.chat_model();
    let chat_effort = settings.chat_effort();
    let task_model = settings.task_model();
    let task_effort = settings.task_effort();
    let skills = Arc::new(
        Skills::load(&settings.skills()).map_err(|error| Error::Skills(error.to_string()))?,
    );
    let connection = Connection::new(settings.broker()?, ClientId::new(settings.client()));
    let broker_token = Token::new(settings.broker_token()?);

    let database = Database::open(&settings.database()).await?;
    let people = database.people();
    let messages = database.messages();
    let answers = database.answers();
    let sessions = database.sessions();
    let entries = database.entries();
    let notices = database.notices();
    let facts = database.facts();
    let tasks = database.tasks();
    let searches = database.task_searches();
    let listings = database.listings();
    let task_reports = database.task_reports();
    let task_live_messages = database.task_live_messages();
    let task_showings = database.task_showings();
    let schedules = database.watch_schedules();
    let purchases = database.purchases();
    let choices = database.choices();
    let kinds = database.kinds();
    let checks = database.checks();
    let seller_answers = database.seller_answers();
    let cursor = database.cursor();

    let stopping = CancellationToken::new();
    let mut interrupt = signal(SignalKind::interrupt()).map_err(Error::Signals)?;
    let mut terminate = signal(SignalKind::terminate()).map_err(Error::Signals)?;
    let stop = stopping.clone();
    tokio::spawn(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = terminate.recv() => {}
        }
        stop.cancel();
    });

    let bell = Bell::new(&SystemClock, &stopping);
    let batches = database.batches();
    let broker = HttpBroker::new(connection, broker_token).map_err(Error::Broker)?;

    let telegram = settings.telegram();
    let inbox = TelegramInbox::new(Bot::new(&token).with_api(&telegram), account);
    let chat = TelegramChat::new(Bot::new(&token).with_api(&telegram), account);

    let bought = PurchaseTables::new(&purchases, &choices, &kinds, &checks, &seller_answers);
    let tables = TaskTables::new(
        &tasks,
        &searches,
        &listings,
        &task_reports,
        &schedules,
        bought,
    );
    let checking_model = Claude::new(Config::new(
        &llm_key,
        &task_model,
        FALLBACK,
        CHECK_EFFORT,
        TOKENS,
    ));
    let checker = LlmChecker::new(&checking_model);
    let criticising_model = Claude::new(Config::new(
        &llm_key,
        &task_model,
        FALLBACK,
        CRITIC_EFFORT,
        TASK_TOKENS,
    ));
    let critic = LlmCritic::new(&criticising_model);
    let task_talk = || {
        let model = Config::new(&llm_key, &task_model, FALLBACK, &task_effort, TASK_TOKENS);

        Talk::new(Box::new(Claude::new(model)), TASK_MOST_CALLS)
    };
    let backend = TaskBackend {
        tables,
        batches: &batches,
        broker: &broker,
        skills: Arc::clone(&skills),
    };
    let session_tables = SessionTables::new(&sessions, &entries, &notices, &facts);
    let queries = OfferSheets::new(LONGEST_QUERY);
    let ranking_tools = RankingTools::new(backend.clone(), session_tables, &checker, &critic);
    let ranking_agent = LlmTask::new(task_talk(), &ranking_tools, &task_model, &task_effort);
    let choosing_tools = ChoosingTools::new(backend, &queries);
    let choosing_agent = LlmTask::new(task_talk(), &choosing_tools, &task_model, &task_effort);
    let buyers = Buyers::new(
        settings.buyer(),
        ranking_agent.edition(),
        choosing_agent.edition(),
    );

    let chat_talk = Talk::new(
        Box::new(Claude::new(Config::new(
            &llm_key,
            &chat_model,
            FALLBACK,
            &chat_effort,
            TOKENS,
        ))),
        MOST_CALLS,
    );
    let chat_backend = ChatBackend {
        batches: &batches,
        sessions: &sessions,
        tasks: tables,
        skills: Arc::clone(&skills),
        buyers,
        broker: &broker,
    };
    let chat_agent = LlmChat::new(chat_talk, chat_backend, &chat_model, &chat_effort);
    let edition = chat_agent.edition().to_owned();

    let let_in = LetInListed::new(&people, &batches).run(&listed).await?;
    info!(people = let_in.len(), "the shopper listens");

    let owner = OperatorOwner::new(operator);
    let turns = Turns::new();
    let press_button = PressButton::new(
        tables,
        &sessions,
        &task_live_messages,
        &task_showings,
        &batches,
        &chat,
        &broker,
    );
    let hear = Hear::new(&people, &batches, &owner, press_button, &chat, &edition);
    let judge_access = JudgeAccess::new(&people, &batches, &chat);
    let ask_waiting = AskAboutWaiting::new(&people, &owner);
    let (said_by_operator, said) = mpsc::channel(16);
    let (admitted, admissions) = mpsc::channel(16);
    let take_turn = TakeTurn::new(
        session_tables,
        tables,
        &messages,
        &answers,
        &batches,
        &chat_agent,
    );
    let send_answers = SendAnswers::new(&answers, tables, &task_showings, &broker, &chat);
    let answering = Answering::new(take_turn, send_answers, &bell, operator);

    let scheduler = TaskScheduler {
        broker: &broker,
        cursor: &cursor,
        tables,
        sessions: &sessions,
        entries: &entries,
        notices: &notices,
        facts: &facts,
        people: &people,
        live_messages: &task_live_messages,
        batches: &batches,
        chat: &chat,
        queries: &queries,
        agents: TaskAgents::new(&ranking_agent, &choosing_agent),
    };
    let running = Arc::new(Mutex::new(HashSet::new()));

    // asked before the first answer is taken: a question whose answer still waits isn't asked twice
    let ask_and_hear_operator = async {
        ask_about_waiting(&ask_waiting).await?;
        operator.listen(said_by_operator).await;

        Ok(())
    };
    let hear_operator = async {
        tokio::select! {
            heard = ask_and_hear_operator => heard,
            () = bell.stopped() => Ok(()),
        }
    };

    let mut loops: Vec<BoxFuture<'_, Result<(), Error>>> = vec![
        listen(inbox, &hear, &chat, &turns, &bell).boxed(),
        serve_people(let_in, admissions, &answering, &bell, &turns).boxed(),
        hear_operator.boxed(),
        judge(said, &judge_access, &admitted, &bell).boxed(),
        scheduler.follow(&bell).boxed(),
        scheduler.close(&bell).boxed(),
        scheduler.cancel(&bell).boxed(),
        scheduler.watches(&bell).boxed(),
        scheduler.paint(&bell).boxed(),
    ];
    for _ in 0..TASK_WORKERS {
        loops.push(scheduler.work(&bell, Arc::clone(&running)).boxed());
    }

    let ended = join_all(loops.into_iter().map(|running| async {
        let ended = running.await;
        stopping.cancel();
        ended
    }));
    let ended = ended.await;
    info!("the shopper stopped");

    ended.into_iter().collect()
}
