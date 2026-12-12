use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use broker_actions::files::FileStore;
use broker_actions::slots::delete_stray_files::DeleteStrayFiles;
use broker_api::{ApiState, Clients, router};
use broker_store::Database;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tokio_util::sync::CancellationToken;

use crate::startup_error::StartupError;
use crate::tick::Tick;

const VERSION: &str = env!("CARGO_PKG_VERSION");

pub struct Broker {
    database: Arc<Database>,
    files: Arc<dyn FileStore>,
    router: Router,
    shutdown: CancellationToken,
}

impl Broker {
    pub fn new(database: Database, files: Arc<dyn FileStore>, clients: Clients) -> Self {
        let database = Arc::new(database);
        let shutdown = CancellationToken::new();
        let api_state = ApiState::new(
            VERSION,
            clients,
            database.clone(),
            files.clone(),
            shutdown.clone(),
        );
        let router = router(api_state);

        Self {
            database,
            files,
            router,
            shutdown,
        }
    }

    pub fn router(&self) -> Router {
        self.router.clone()
    }

    pub async fn serve(self, address: SocketAddr) -> Result<(), StartupError> {
        let stray = DeleteStrayFiles::new(&*self.database, &*self.files).run().await?;
        if !stray.is_empty() {
            tracing::info!(
                count = stray.len(),
                "deleted the files a crash left unrecorded"
            );
        }

        let listener = TcpListener::bind(address)
            .await
            .map_err(|source| StartupError::Listen { address, source })?;

        let mut terminate = signal(SignalKind::terminate())?;
        let shutdown = self.shutdown.clone();
        let stop_signal = async move {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
            tracing::info!("broker stopping");
            shutdown.cancel();
        };

        let tick = Tick::new(
            self.database.clone(),
            self.files.clone(),
            Duration::from_secs(1),
            self.shutdown.clone(),
        );
        let tick_task = tokio::spawn(tick.run());
        tracing::info!(listen = %address, version = VERSION, "broker started");

        axum::serve(listener, self.router).with_graceful_shutdown(stop_signal).await?;
        tick_task.await.ok();
        self.database.close().await;

        Ok(())
    }
}
