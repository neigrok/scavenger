use std::net::SocketAddr;

use axum::Router;
use broker_api::{ApiState, Clients, router};
use broker_store::Database;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};

use crate::startup_error::StartupError;

const VERSION: &str = env!("CARGO_PKG_VERSION");

pub struct Broker {
    database: Database,
    router: Router,
}

impl Broker {
    pub fn new(database: Database, clients: Clients) -> Self {
        let api_state = ApiState::new(VERSION, clients);
        let router = router(api_state);

        Self { database, router }
    }

    pub fn router(&self) -> Router {
        self.router.clone()
    }

    pub async fn serve(self, address: SocketAddr) -> Result<(), StartupError> {
        let listener = TcpListener::bind(address)
            .await
            .map_err(|source| StartupError::Listen { address, source })?;

        let mut terminate = signal(SignalKind::terminate())?;
        let shutdown = async move {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
        };

        tracing::info!(listen = %address, version = VERSION, "broker started");

        axum::serve(listener, self.router).with_graceful_shutdown(shutdown).await?;
        self.database.close().await;

        Ok(())
    }
}
