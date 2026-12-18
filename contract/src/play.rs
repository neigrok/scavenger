use std::time::Instant;

use uuid::Uuid;

use crate::broker::Broker;
use crate::cast::FIRST_OWNER;
use crate::checks::number;
use crate::compose::Compose;
use crate::errors::ContractError;
use crate::event_log;
use crate::ledger::Ledger;
use crate::scenes::{
    answers, cancel, expiry, findings, late_registration, registration, restart_during_upload,
    schedule_runs, serving,
};

pub fn play(broker: &Broker, compose: &Compose) -> Result<(), ContractError> {
    let run_id = Uuid::new_v4();
    let started = Instant::now();

    let reader = broker.counterparty(FIRST_OWNER)?;
    let step = "read the log's end before the run";
    let before = number(
        step,
        &reader.get(step, "/counterparties?limit=1")?.checked(200)?,
        "/events_seq",
    )?;
    let mut ledger = Ledger::new(before);
    println!(
        "contract run {run_id} against {}, from seq {before}",
        broker.base()
    );

    registration::play(broker, &mut ledger, run_id)?;
    println!(
        "{:>4} s  two counterparties register, a third unregisters",
        started.elapsed().as_secs()
    );

    let order = answers::play(broker, &mut ledger, run_id)?;
    println!(
        "{:>4} s  an order is answered yes and no, and neither answer changes",
        started.elapsed().as_secs()
    );

    findings::play(broker, &mut ledger, &order)?;
    println!(
        "{:>4} s  a finding is reserved, uploaded and readied; a slot released",
        started.elapsed().as_secs()
    );

    let n = late_registration::play(broker, &mut ledger, &order, run_id)?;
    println!(
        "{:>4} s  a late counterparty is offered the order and reserves slot {n}",
        started.elapsed().as_secs()
    );

    restart_during_upload::play(broker, compose, &mut ledger, &order, n)?;
    println!(
        "{:>4} s  an upload cut off by a restart stores nothing and keeps the earlier photo",
        started.elapsed().as_secs()
    );

    let served_by = serving::play(broker, &mut ledger, &order)?;
    println!(
        "{:>4} s  the counterparty that said yes places an order serving it, and no other can",
        started.elapsed().as_secs()
    );
    cancel::play(broker, &mut ledger, &order)?;
    println!(
        "{:>4} s  the order is cancelled by its owner alone",
        started.elapsed().as_secs()
    );
    serving::play_after_its_end(broker, &mut ledger, &order, &served_by)?;
    println!(
        "{:>4} s  nothing serves the cancelled order, and what served it is cancelled by its owner",
        started.elapsed().as_secs()
    );

    expiry::play(broker, &mut ledger, run_id)?;
    println!(
        "{:>4} s  an order expires with an open slot, whose photo is gone",
        started.elapsed().as_secs()
    );

    schedule_runs::play(broker, &mut ledger, run_id)?;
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
