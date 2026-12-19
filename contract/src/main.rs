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
#[command(about = "Plays the broker's contract against a broker of its own")]
struct Args {
    #[arg(long, env = "CONTRACT_BROKER", default_value = "http://127.0.0.1:7710")]
    broker: String,
    #[arg(long, env = "CONTRACT_CLIENTS", default_value = "infra/clients.toml")]
    clients: String,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(
        about = "The whole contract once, in about three minutes, against a broker it starts, restarts once and removes"
    )]
    Play {
        #[arg(long, default_value = "infra/compose.contract.yaml")]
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
            let compose = Compose::new(compose);

            if let Err(error) = compose.up() {
                eprintln!("the contract can't be played: {error}");
                return ExitCode::FAILURE;
            }

            // its broker goes whatever the run came to, so nothing of it outlives the run
            let played = play::play(&broker, &compose);
            let removed = compose.down();

            if let Err(error) = played {
                eprintln!("the contract is broken: {error}");
                return ExitCode::FAILURE;
            }
            if let Err(error) = removed {
                eprintln!("the contract held, but its broker stays: {error}");
                return ExitCode::FAILURE;
            }

            ExitCode::SUCCESS
        }
    }
}
