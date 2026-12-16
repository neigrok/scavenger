use std::time::Duration;

use futures_util::future::join_all;
use llm::claude::{Claude, Config};
use llm::conversation::Talk;
use operator::Operator;
use seeker::http_broker::{HttpBroker, Token};
use seeker::ids::ClientId;
use seeker::port::Connection;
use shopper_actions::answers::send_answers::SendAnswers;
use shopper_actions::answers::take_turn::TakeTurn;
use shopper_actions::requests::send_request::SendRequest;
use shopper_agent::llm_agent::LlmAgent;
use shopper_agent::tools::ShopperTools;
use shopper_chat::telegram::{TelegramChat, TelegramInbox};
use shopper_store::Database;
use telegram_bot::bot::Bot;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use tracing::info;

use crate::answer::Answering;
use crate::config::Settings;
use crate::error::Error;
use crate::listen::listen;
use crate::send::send;

// the model the shopper talks as; one that declines is asked again by the API, of a model it picks
const MODEL: &str = "claude-sonnet-5-5";
// a single answer's own fallback, which the agent's conversation leaves to the API
const FALLBACK: &str = "claude-sonnet-5";
// past its most tool calls in a turn, the model answers with what it has
const MOST_CALLS: usize = 10;
// past this, a turn is given up and the person asked to write again; a stop waits for it
const MOST_TIME: Duration = Duration::from_secs(120);

// hears the shopper's chats, answers each person in turns of their own and sends the broker their requests until
// stopped; a failing store stops them all
pub async fn run(settings: &Settings, operator: Option<&dyn Operator>) -> Result<(), Error> {
    // every setting is read before the bot listens, so a missing one fails before anyone is answered
    let people = settings.people()?;
    let token = settings.bot_token()?;
    let account = settings.bot_account()?;
    let llm_key = settings.llm_key()?;
    let connection = Connection::new(settings.broker()?, ClientId::new(settings.client()));
    let broker_token = Token::new(settings.broker_token()?);
    let cadence = settings.cadence();

    let database = Database::open(&settings.database(), account).await?;
    let messages = database.messages();
    let answers = database.answers();
    let requests = database.requests();
    let inbox = TelegramInbox::new(Bot::new(&token));
    let chat = TelegramChat::new(Bot::new(&token));

    let broker = HttpBroker::new(connection, broker_token).map_err(Error::Broker)?;
    let claude = Claude::new(Config::new(&llm_key, MODEL, FALLBACK, "medium", 8000));
    let agent = LlmAgent::new(
        Talk::new(Box::new(claude), MOST_CALLS),
        ShopperTools::new(account, &requests, &broker),
        MOST_TIME,
    );

    // a stop is taken between batches and between turns, never in the middle of one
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

    // each person's turns wait to be woken by their words, so one person's turn never holds up another's
    let turns = people.all().iter().map(|person| (person, Notify::new())).collect::<Vec<_>>();
    info!(people = turns.len(), "the shopper listens");

    let listening = async {
        let listened = listen(inbox, &people, &messages, &chat, &turns, &stopping).await;
        stopping.cancel();
        listened
    };

    let requests_changed = Notify::new();
    let answering = Answering::new(
        TakeTurn::new(&messages, &answers, &requests, &agent),
        SendAnswers::new(&answers, &chat),
        operator,
        &requests_changed,
    );
    let answered = turns.iter().map(|(person, wake)| answering.run(person, wake, &stopping));

    let send_request = SendRequest::new(&requests, &broker, &cadence);
    let sending = send(
        &requests,
        &send_request,
        operator,
        &requests_changed,
        &stopping,
    );

    let (listened, answered, sent) = tokio::join!(listening, join_all(answered), sending);
    info!("the shopper stopped");

    listened?;
    sent?;
    answered.into_iter().collect()
}
