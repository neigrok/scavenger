use std::sync::Arc;
use std::time::Duration;

use maintenance_actions::chat::OperatorChat;
use maintenance_docker::engine::DockerEngine;
use maintenance_domain::watch::Watch;
use time::OffsetDateTime;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::warn;

// how often the watch looks for repeats whose hour is out, and for services steady again
const LOOKING: Duration = Duration::from_secs(60);

// tells the operator what goes wrong with the services as the engine shows it, folded so it never floods them
pub async fn keep_watch(
    engine: DockerEngine,
    chat: Arc<dyn OperatorChat>,
    shutdown: CancellationToken,
) {
    let (seen, mut sightings) = mpsc::channel(256);
    let watching = engine.watch(seen);
    tokio::pin!(watching);

    let mut watch = Watch::new();
    let mut looking = tokio::time::interval(LOOKING);

    loop {
        let lines = tokio::select! {
            _ = shutdown.cancelled() => return,
            () = &mut watching => return,
            Some(sighting) = sightings.recv() => watch.saw(sighting, OffsetDateTime::now_utc()),
            _ = looking.tick() => watch.due(OffsetDateTime::now_utc()),
        };

        for line in lines {
            if let Err(error) = chat.tell(&line).await {
                warn!(%error, "the operator can't be told what the watch saw");
            }
        }
    }
}
