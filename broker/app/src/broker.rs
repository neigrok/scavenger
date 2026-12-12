use axum::Router;
use broker_api::{ApiState, router};
use broker_store::Database;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};

use crate::config::Config;
use crate::startup_error::StartupError;

const VERSION: &str = env!("CARGO_PKG_VERSION");

pub struct Broker {
    config: Config,
    database: Database,
    router: Router,
}

impl Broker {
    pub fn new(config: Config, database: Database) -> Self {
        let api_state = ApiState::new(VERSION);
        let router = router(api_state);

        Self {
            config,
            database,
            router,
        }
    }

    pub fn router(&self) -> Router {
        self.router.clone()
    }

    pub async fn serve(self) -> Result<(), StartupError> {
        let address = self.config.listen;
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
