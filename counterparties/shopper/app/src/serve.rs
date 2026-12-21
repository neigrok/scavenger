use std::sync::Arc;

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, join_all};
use llm::claude::{Claude, Config};
use llm::conversation::Talk;
use operator::maintenance::MaintenanceOperator;
use shopper_actions::answers::send_answers::SendAnswers;
use shopper_actions::errands::press_button::PressButton;
use shopper_actions::messages::hear::Hear;
use shopper_actions::people::judge_access::JudgeAccess;
use shopper_actions::people::let_in_listed::LetInListed;
use shopper_actions::sessions::SessionTables;
use shopper_actions::sessions::chat_agent::ChatAgent;
use shopper_actions::sessions::take_turn::TakeTurn;
use shopper_agent::chat_agent::LlmChat;
use shopper_agent::skills::Skills;
use shopper_chat::telegram::{TelegramChat, TelegramInbox};
use shopper_store::Database;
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
use crate::people::{Turns, judge, serve_people};
use crate::timing::{Bell, RingingBatches, SystemClock};

// the chat agent's fallback when its model declines
const FALLBACK: &str = "claude-sonnet-5-5";
// past its most tool calls in a turn, the model answers with what it has
const MOST_CALLS: usize = 20;

// hears the shopper's chats and answers each person in turns of their own, until stopped
pub async fn run(settings: &Settings, operator: &MaintenanceOperator) -> Result<(), Error> {
    // every setting is read before the bot listens, so a missing one fails before anyone is answered
    let listed = settings.people()?;
    let token = settings.bot_token()?;
    let account = settings.bot_account()?;
    let llm_key = settings.llm_key()?;
    let chat_model = settings.chat_model();
    let chat_effort = settings.chat_effort();
    let skills =
        Skills::load(&settings.skills()).map_err(|error| Error::Skills(error.to_string()))?;

    let database = Database::open(&settings.database()).await?;
    let people = database.people();
    let messages = database.messages();
    let answers = database.answers();
    let errands = database.errands();
    let showings = database.showings();
    let live_messages = database.live_messages();
    let sessions = database.sessions();
    let entries = database.entries();
    let notices = database.notices();
    let facts = database.facts();

    // a stop is taken between steps and between turns, never in the middle of one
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
    let kept_batches = database.batches();
    let batches = RingingBatches::new(&kept_batches, &bell);

    let inbox = TelegramInbox::new(Bot::new(&token), account);
    let chat = TelegramChat::new(Bot::new(&token), account);
    let talker = Claude::new(Config::new(
        &llm_key,
        &chat_model,
        FALLBACK,
        &chat_effort,
        8000,
    ));
    let chat_agent = LlmChat::new(
        Talk::new(Box::new(talker), MOST_CALLS),
        &batches,
        Arc::new(skills),
        &chat_model,
        &chat_effort,
    );
    let edition = chat_agent.edition().to_owned();

    let let_in = LetInListed::new(&people, &batches).run(&listed).await?;
    info!(people = let_in.len(), "the shopper listens");

    // someone off the list asks the owner, whose answers maintenance brings
    let owner = OperatorOwner::new(operator);
    let turns = Turns::new();
    let press_button = PressButton::new(&live_messages, &showings, &errands, &batches, &chat);
    let hear = Hear::new(
        &people,
        &messages,
        &batches,
        &owner,
        press_button,
        &chat,
        &edition,
    );
    let judge_access = JudgeAccess::new(&people, &batches, &chat);
    let (said_by_operator, said) = mpsc::channel(16);
    let (admitted, admissions) = mpsc::channel(16);
    let tables = SessionTables::new(&sessions, &entries, &notices, &facts);
    let take_turn = TakeTurn::new(tables, &messages, &answers, &batches, &chat_agent);
    let send_answers = SendAnswers::new(&answers, &chat);
    let answering = Answering::new(take_turn, send_answers, &bell, operator);

    let hear_operator = async {
        tokio::select! {
            () = operator.listen(said_by_operator) => {}
            () = bell.stopped() => {}
        }

        Ok(())
    };

    let loops: Vec<BoxFuture<'_, Result<(), Error>>> = vec![
        listen(inbox, &hear, &chat, &turns, &bell).boxed(),
        serve_people(let_in, admissions, &answering, &bell, &turns).boxed(),
        hear_operator.boxed(),
        judge(said, &judge_access, &admitted, &bell).boxed(),
    ];

    // a loop ends at a stop, or when it can't go on, and then the others stop too
    let ended = join_all(loops.into_iter().map(|running| async {
        let ended = running.await;
        stopping.cancel();
        ended
    }));
    let ended = ended.await;
    info!("the shopper stopped");

    ended.into_iter().collect()
}
