mod config;
mod error;
mod search;
mod watch;

use clap::Parser;
use operator::Operator;
use operator::telegram_bot::{Config as BotConfig, TelegramBot};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::util::SubscriberInitExt;

use crate::config::{Cli, Command, Settings};
use crate::error::Error;

#[tokio::main]
async fn main() -> Result<(), Error> {
    let cli = Cli::parse();
    let settings = Settings::read(&cli.config)?;
    let command = cli.command.unwrap_or(Command::Watch);

    let log_filter =
        EnvFilter::builder().with_default_directive(LevelFilter::INFO.into()).from_env_lossy();
    tracing_subscriber::fmt()
        .json()
        .flatten_event(true)
        .with_env_filter(log_filter)
        .finish()
        .init();

    let outcome = match &command {
        Command::Watch => watch::run(&settings).await,
        Command::Search { words, limit } => search::run(&settings, words, *limit).await,
        Command::BotChats => {
            let bot = TelegramBot::new(BotConfig {
                token: settings.bot_token()?,
                chat: 0,
            });

            for chat in bot.chats().await? {
                println!("{}  {}", chat.id(), chat.name());
            }

            Ok(())
        }
    };

    // the operator hears of a failure from the bot, as of everything else
    if let Err(error) = &outcome
        && let (Ok(token), Ok(chat)) = (settings.bot_token(), settings.operator_chat())
    {
        let bot = TelegramBot::new(BotConfig { token, chat });
        let told = bot.tell(&format!("The finder's {} stopped: {error}", command.name())).await;

        if let Err(not_told) = told {
            tracing::warn!(error = %not_told, "the operator can't be told the finder stopped");
        }
    }

    outcome
}
