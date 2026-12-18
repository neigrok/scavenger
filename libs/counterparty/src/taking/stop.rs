use std::io;

use tokio::signal::unix::{SignalKind, signal};

// waits until somebody stops the counterparty, at its terminal or by stopping its container. Nothing needs finishing then: a
// delivery cut off goes on in its own slot at the next start
pub async fn asked() -> io::Result<()> {
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;

    tokio::select! {
        _ = interrupt.recv() => {}
        _ = terminate.recv() => {}
    }

    Ok(())
}
