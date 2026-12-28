use clap::Parser;
use counterparty::placing::counterparties::{Counterparty, CounterpartyState};
use counterparty::placing::ids::{ClientId, OrderId};
use counterparty::placing::orders::{Answer, Answered};
use counterparty::placing::port::Connection;
use counterparty::placing::testing::FakeBroker;
use reqwest::Url;
use scout::cli::{Cli, Command};
use scout::error::Error;
use scout::home::Home;
use scout::scout::Scout;
use scout::store::database::Database;
use tempfile::TempDir;
use time::OffsetDateTime;
use time::macros::datetime;
use uuid::Uuid;

// a scout in a folder of its own, at a broker with a shop that looks and one that says no
pub struct Harness {
    pub broker: FakeBroker,
    pub folder: TempDir,
}

impl Harness {
    pub fn new() -> Self {
        let at = datetime!(2026-01-01 10:00 UTC);
        let counterparty = |id: &str| {
            Counterparty::new(
                ClientId::new(id.to_owned()),
                id.to_owned(),
                None,
                at,
                CounterpartyState::Registered,
            )
        };
        let no = Answered::new(Answer::No, Some("Only sells cars".to_owned()), at);
        let connection = Connection::new(
            Url::parse("http://broker.test/").unwrap(),
            ClientId::new("scout".to_owned()),
        );

        Self {
            broker: FakeBroker::new(
                connection,
                vec![
                    (
                        counterparty("big-shop"),
                        Some(Answered::new(Answer::Yes, None, at)),
                    ),
                    (counterparty("car-shop"), Some(no)),
                ],
            ),
            folder: tempfile::tempdir().unwrap(),
        }
    }

    pub fn order(number: u128) -> OrderId {
        OrderId::new(Uuid::from_u128(number))
    }

    // each command opens what the last one left, as a process of its own does
    pub async fn run(&self, typed: &str, next_order: u128) -> Result<String, Error> {
        let now: OffsetDateTime = datetime!(2026-01-01 10:05 UTC);
        let cli = Cli::try_parse_from(["scout"].into_iter().chain(typed.split(' '))).unwrap();
        let Command::Work(work) = &cli.command else {
            unreachable!("a test's scout is connected");
        };

        let home = Home::new(self.folder.path().to_path_buf());
        let database = Database::open(&home.database()).await?;
        let answer = Scout::new(&self.broker, &database, &home)
            .run(work, Self::order(next_order), now)
            .await?;

        match cli.json {
            true => answer.json(&home),
            false => answer.text(&home),
        }
    }
}
