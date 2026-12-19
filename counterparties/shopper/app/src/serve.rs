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
use shopper_actions::answers::take_turn::TakeTurn;
use shopper_actions::errands::paint_errands::PaintErrands;
use shopper_actions::errands::press_button::PressButton;
use shopper_actions::errands::wake_errands::WakeErrands;
use shopper_actions::log::follow_log::FollowLog;
use shopper_actions::messages::hear::Hear;
use shopper_actions::people::judge_access::JudgeAccess;
use shopper_actions::people::let_in_listed::LetInListed;
use shopper_actions::steps::release_steps::ReleaseSteps;
use shopper_actions::workers::work::Worker;
use shopper_agent::llm_agent::LlmAgent;
use shopper_agent::tools::ShopperTools;
use shopper_chat::telegram::{TelegramChat, TelegramInbox};
use shopper_domain::step::Lane;
use shopper_models::compare::LlmComparer;
use shopper_models::sift::LlmSifter;
use shopper_store::Database;
use telegram_bot::bot::Bot;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::info;

use crate::answer::Answering;
use crate::config::Settings;
use crate::error::Error;
use crate::follow::follow;
use crate::listen::listen;
use crate::owner::OperatorOwner;
use crate::people::{Turns, judge, serve_people};
use crate::timing::{Bell, RingingBatches, SystemClock};
use crate::wake::wake;
use crate::work::Working;

// the model the shopper talks as, sifts and compares with, and the one asked when it declines
const MODEL: &str = "claude-sonnet-5-5";
const FALLBACK: &str = "claude-sonnet-5";
// past its most tool calls in a turn, the model answers with what it has
const MOST_CALLS: usize = 10;
// past this, a turn is given up and the person asked to write again; a stop waits for it
const MOST_TIME: Duration = Duration::from_secs(120);
// how many steps of each kind are underway at most, over all errands; a chat is told one thing at a time
const BROKER_WORKERS: usize = 8;
const MODEL_WORKERS: usize = 4;
// a chat is told one thing at a time whatever the workers, so these only bound how many chats are told at once
const CHAT_WORKERS: usize = 4;

// hears the shopper's chats and answers each person in turns of their own, while their errands are worked side by side,
// until stopped
pub async fn run(settings: &Settings, operator: &MaintenanceOperator) -> Result<(), Error> {
    // every setting is read before the bot listens, so a missing one fails before anyone is answered
    let listed = settings.people()?;
    let token = settings.bot_token()?;
    let account = settings.bot_account()?;
    let llm_key = settings.llm_key()?;
    let connection = Connection::new(settings.broker()?, ClientId::new(settings.client()));
    let broker_token = Token::new(settings.broker_token()?);

    let database = Database::open(&settings.database()).await?;
    let people = database.people();
    let messages = database.messages();
    let answers = database.answers();
    let errands = database.errands();
    let steps = database.steps();
    let showings = database.showings();
    let live_messages = database.live_messages();
    let markets = database.markets();
    let cursor = database.cursor();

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

    // whoever changes an errand rings for all the loops
    let bell = Bell::new(&SystemClock, &stopping);
    let kept_batches = database.batches();
    let batches = RingingBatches::new(&kept_batches, &bell);

    let broker = HttpBroker::new(connection, broker_token).map_err(Error::Broker)?;
    let inbox = TelegramInbox::new(Bot::new(&token), account);
    let chat = TelegramChat::new(Bot::new(&token), account);
    let talker = Claude::new(Config::new(&llm_key, MODEL, FALLBACK, "low", 8000));
    let agent = LlmAgent::new(
        Talk::new(Box::new(talker), MOST_CALLS),
        ShopperTools::new(&errands, &showings, &markets, &batches, &broker, &chat),
        MOST_TIME,
    );
    let sifting = Claude::new(Config::new(&llm_key, MODEL, FALLBACK, "low", 8000));
    let sifter = LlmSifter::new(Box::new(sifting));
    let comparing = Claude::new(Config::new(&llm_key, MODEL, FALLBACK, "medium", 8000));
    let comparer = LlmComparer::new(Box::new(comparing));

    let released = ReleaseSteps::new(&steps, &batches).run().await?;
    let let_in = LetInListed::new(&people, &batches).run(&listed).await?;
    info!(people = let_in.len(), released, "the shopper listens");

    // someone off the list asks the owner, whose answers maintenance brings
    let owner = OperatorOwner::new(operator);
    let turns = Turns::new();
    let press_button = PressButton::new(&live_messages, &showings, &errands, &batches, &chat);
    let hear = Hear::new(&people, &messages, &batches, &owner, press_button, &chat);
    let judge_access = JudgeAccess::new(&people, &batches, &chat);
    let (said_by_operator, said) = mpsc::channel(16);
    let (admitted, admissions) = mpsc::channel(16);
    let take_turn = TakeTurn::new(
        &messages,
        &answers,
        &errands,
        &showings,
        &live_messages,
        &agent,
    );
    let send_answers = SendAnswers::new(&answers, &chat);
    let answering = Answering::new(take_turn, send_answers, &bell, operator);

    let follow_log = FollowLog::new(&broker, &cursor, &steps, &errands, &batches);
    let wake_errands = WakeErrands::new(&errands, &batches);
    let paint_errands = PaintErrands::new(&errands, &live_messages, &chat);
    let worker = Worker::new(&broker, &markets, &sifter, &comparer, &chat);
    let lanes = [
        (Lane::Broker, BROKER_WORKERS),
        (Lane::Models, MODEL_WORKERS),
        (Lane::Chat, CHAT_WORKERS),
    ];
    let lanes = lanes.map(|(lane, workers)| {
        let working = Working::new(lane, &steps, &errands, &batches, &worker, &bell, operator);
        (working, workers)
    });

    let hear_operator = async {
        tokio::select! {
            () = operator.listen(said_by_operator) => {}
            () = bell.stopped() => {}
        }

        Ok(())
    };

    let mut loops: Vec<BoxFuture<'_, Result<(), Error>>> = vec![
        listen(inbox, &hear, &chat, &turns, &bell).boxed(),
        follow(&follow_log, &bell, operator).boxed(),
        wake(&wake_errands, &bell).boxed(),
        serve_people(
            let_in,
            admissions,
            &answering,
            &paint_errands,
            &bell,
            &turns,
        )
        .boxed(),
        hear_operator.boxed(),
        judge(said, &judge_access, &admitted, &bell).boxed(),
    ];
    for (working, workers) in &lanes {
        loops.extend((0..*workers).map(|_| working.run().boxed()));
    }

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
