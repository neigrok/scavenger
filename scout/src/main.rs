use std::path::Path;
use std::process::ExitCode;

use clap::Parser;
use clients::clients_file::ClientsFile;
use counterparty::placing::ids::OrderId;
use counterparty::placing::port::{Broker, Window};
use scout::answers::answer::Answer;
use scout::cli::{Cli, Command, ConnectArgs};
use scout::connection::Connection;
use scout::error::Error;
use scout::home::Home;
use scout::scout::Scout;
use scout::store::database::Database;
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();

    match run(&cli).await {
        Ok(said) => {
            println!("{said}");
            ExitCode::SUCCESS
        }
        Err(error) if cli.json => {
            eprintln!(
                "{}",
                json!({ "error": error.to_string(), "next": error.next_step() })
            );
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("error: {error}\nnext: {}", error.next_step());
            ExitCode::FAILURE
        }
    }
}

async fn run(cli: &Cli) -> Result<String, Error> {
    let connection = match &cli.connection {
        Some(path) => path.clone(),
        None => Connection::default_path()?,
    };
    let home = match &cli.home {
        Some(folder) => Home::new(folder.clone()),
        None => Home::beside_executable()?,
    };

    let answer = match &cli.command {
        Command::Connect(args) => connect(args, &connection).await?,
        Command::Work(work) => {
            let broker = Connection::read(&connection)?.broker()?;
            home.prepare()?;
            let database = Database::open(&home.database()).await?;

            Scout::new(&broker, &database, &home)
                .run(
                    work,
                    OrderId::new(Uuid::new_v4()),
                    OffsetDateTime::now_utc(),
                )
                .await?
        }
    };

    match cli.json {
        true => answer.json(&home),
        false => answer.text(&home),
    }
}

// kept only once the broker has taken the token
async fn connect(args: &ConnectArgs, path: &Path) -> Result<Answer, Error> {
    let token = match (&args.token, &args.clients) {
        (Some(token), _) => token.clone(),
        (None, Some(clients)) => ClientsFile::read(clients)?.token(&args.client)?.to_owned(),
        (None, None) => return Err(Error::NoToken),
    };

    let connection = Connection::new(&args.broker, &args.client, &token);
    let sources = connection.broker()?.counterparties(None, Window::new(0, 1)).await?;
    connection.write(path)?;

    Ok(Answer::new("connected", "client")
        .with_opening(vec![format!(
            "connected to {} as {}; {} sources are known there. Kept in {}",
            args.broker,
            args.client,
            sources.total(),
            path.display()
        )])
        .with_fact("client", json!(args.client))
        .with_fact("broker", json!(args.broker.as_str()))
        .with_fact("kept_in", json!(path)))
}
