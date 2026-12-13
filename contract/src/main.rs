mod broker;
mod cast;
mod checks;
mod compose;
mod errors;
mod event_log;
mod ledger;
mod play;
mod scenes;

use std::path::Path;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use clients::clients_file::ClientsFile;

use crate::broker::Broker;
use crate::compose::Compose;

#[derive(Parser)]
#[command(about = "Plays the broker's contract against a running broker")]
struct Args {
    #[arg(long, env = "CONTRACT_BROKER", default_value = "http://127.0.0.1:7700")]
    broker: String,
    #[arg(long, env = "CONTRACT_CLIENTS", default_value = "infra/clients.toml")]
    clients: String,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(
        about = "The whole contract once, in about three minutes, restarting the broker once"
    )]
    Play {
        #[arg(long, default_value = "infra/compose.yaml")]
        compose: String,
    },
}

fn main() -> ExitCode {
    let args = Args::parse();

    let clients = match ClientsFile::read(Path::new(&args.clients)) {
        Ok(clients) => clients,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };

    match args.command {
        Command::Play { compose } => {
            let broker = Broker::new(args.broker, clients);
            match play::play(&broker, &Compose::new(compose)) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("the contract is broken: {error}");
                    ExitCode::FAILURE
                }
            }
        }
    }
}
