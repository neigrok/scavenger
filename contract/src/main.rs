mod broker;
mod cast;
mod checks;
mod clients;
mod compose;
mod errors;
mod event_log;
mod ledger;
mod scenes;

use std::process::ExitCode;
use std::time::Instant;

use clap::Parser;
use uuid::Uuid;

use crate::broker::Broker;
use crate::cast::FIRST_SEEKER;
use crate::checks::number;
use crate::clients::Clients;
use crate::compose::Compose;
use crate::errors::ContractError;
use crate::ledger::Ledger;
use crate::scenes::{
    answers, cancel, expiry, findings, late_registration, registration, restart_during_upload,
    schedule_runs,
};

#[derive(Parser)]
#[command(
    about = "Plays the broker's contract against a running broker, then checks its event log"
)]
struct Args {
    #[arg(long, default_value = "http://127.0.0.1:7700")]
    broker: String,
    #[arg(long, default_value = "infra/clients.toml")]
    clients: String,
    #[arg(long, default_value = "infra/compose.yaml")]
    compose: String,
}

fn main() -> ExitCode {
    let args = Args::parse();

    match play(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("the contract is broken: {error}");
            ExitCode::FAILURE
        }
    }
}

fn play(args: Args) -> Result<(), ContractError> {
    let clients = Clients::read(&args.clients)?;
    let broker = Broker::new(args.broker, clients);
    let compose = Compose::new(args.compose);
    let run_id = Uuid::new_v4();
    let started = Instant::now();

    let reader = broker.client(FIRST_SEEKER)?;
    let step = "read the log's end before the run";
    let before = number(
        step,
        &reader.get(step, "/finders?limit=1")?.checked(200)?,
        "/events_seq",
    )?;
    let mut ledger = Ledger::new(before);
    println!(
        "contract run {run_id} against {}, from seq {before}",
        broker.base()
    );

    registration::play(&broker, &mut ledger, run_id)?;
    println!(
        "{:>4} s  two finders register, a third unregisters",
        started.elapsed().as_secs()
    );

    let order = answers::play(&broker, &mut ledger, run_id)?;
    println!(
        "{:>4} s  an order is answered yes and no, and neither answer changes",
        started.elapsed().as_secs()
    );

    findings::play(&broker, &mut ledger, &order)?;
    println!(
        "{:>4} s  a finding is reserved, uploaded and readied; a slot released",
        started.elapsed().as_secs()
    );

    let n = late_registration::play(&broker, &mut ledger, &order, run_id)?;
    println!(
        "{:>4} s  a late finder is offered the order and reserves slot {n}",
        started.elapsed().as_secs()
    );

    restart_during_upload::play(&broker, &compose, &mut ledger, &order, n)?;
    println!(
        "{:>4} s  an upload cut off by a restart stores nothing and keeps the earlier photo",
        started.elapsed().as_secs()
    );

    cancel::play(&broker, &mut ledger, &order)?;
    println!(
        "{:>4} s  the order is cancelled by its seeker alone",
        started.elapsed().as_secs()
    );

    expiry::play(&broker, &mut ledger, run_id)?;
    println!(
        "{:>4} s  an order expires with an open slot, whose photo is gone",
        started.elapsed().as_secs()
    );

    schedule_runs::play(&broker, &mut ledger, run_id)?;
    println!(
        "{:>4} s  a schedule runs three times, each run cancelling the last",
        started.elapsed().as_secs()
    );

    let events = event_log::read_from_zero(&reader)?;
    let checked = ledger.check(&events)?;
    println!(
        "{:>4} s  the log runs from seq 1 to {} with no gap, and holds the run's {} events in the order it caused them",
        started.elapsed().as_secs(),
        checked.last_seq(),
        checked.ours(),
    );

    Ok(())
}
