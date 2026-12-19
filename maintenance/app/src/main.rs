use std::sync::Arc;

use clap::Parser;
use clients::clients_file::ClientsFile;
use maintenance::config::{Cli, Command, Settings};
use maintenance::error::Error;
use maintenance::maintenance::Maintenance;
use maintenance_actions::chat::OperatorChat;
use maintenance_api::identity::Clients;
use maintenance_chat::telegram::{TelegramChat, TelegramInbox};
use maintenance_docker::engine::DockerEngine;
use maintenance_store::Database;
use telegram_bot::bot::Bot;
use telegram_bot::ids::ChatId;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::util::SubscriberInitExt;

#[tokio::main]
async fn main() -> Result<(), Error> {
    let cli = Cli::parse();
    let settings = Settings::read(&cli.config)?;

    let log_filter =
        EnvFilter::builder().with_default_directive(LevelFilter::INFO.into()).from_env_lossy();
    tracing_subscriber::fmt()
        .json()
        .flatten_event(true)
        .with_env_filter(log_filter)
        .finish()
        .init();

    match cli.command.unwrap_or(Command::Serve) {
        Command::Serve => {}
        Command::BotChats => {
            let bot = Bot::new(&settings.bot_token()?);

            for chat in bot.recent_chats().await? {
                println!("{}  {}", chat.id().value(), chat.name());
            }

            return Ok(());
        }
    }

    let token = settings.bot_token()?;
    let operator = ChatId::new(settings.operator_chat()?);
    let chat = Arc::new(TelegramChat::new(Bot::new(&token), operator));
    let inbox = TelegramInbox::new(Bot::new(&token), operator);

    let outcome = async {
        let clients = ClientsFile::read(&settings.clients())?;
        let database = Database::open(&settings.database()).await?;
        let maintenance = Maintenance::new(&database, chat.clone(), Clients::new(&clients));

        // its own troubles go unwatched: telling them would only add to them
        let engine = settings.docker().map(|address| {
            DockerEngine::new(&address, &settings.project(), &["maintenance", "docker"])
        });

        maintenance.serve(settings.listen()?, inbox, engine).await
    }
    .await;

    // the chat may still take a line when the rest of maintenance can't run
    if let Err(error) = &outcome
        && let Err(not_told) = chat.tell(&format!("Maintenance stopped: {error}")).await
    {
        tracing::warn!(error = %not_told, "the operator can't be told maintenance stopped");
    }

    outcome
}
