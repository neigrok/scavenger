use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::routing::get;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};

use crate::broker::{Broker, Connection};
use crate::routes::get_health::get_health;
use crate::routes::get_home::get_home;
use crate::routes::get_stylesheet::get_stylesheet;
use crate::startup_error::StartupError;

#[derive(Clone)]
pub struct UiState {
    connection: Arc<Connection>,
    broker: Arc<dyn Broker>,
}

impl UiState {
    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    pub fn broker(&self) -> &dyn Broker {
        &*self.broker
    }
}

pub struct Ui {
    router: Router,
}

impl Ui {
    pub fn new(connection: Connection, broker: Arc<dyn Broker>) -> Self {
        let state = UiState {
            connection: Arc::new(connection),
            broker,
        };
        let router = Router::new()
            .route("/", get(get_home))
            .route("/health", get(get_health))
            .route("/assets/ui.css", get(get_stylesheet))
            .with_state(state);

        Self { router }
    }

    pub fn router(self) -> Router {
        self.router
    }

    pub async fn serve(self, address: SocketAddr) -> Result<(), StartupError> {
        let listener = TcpListener::bind(address)
            .await
            .map_err(|source| StartupError::Listen { address, source })?;

        let mut terminate = signal(SignalKind::terminate())?;
        let stop_signal = async move {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
            tracing::info!("ui stopping");
        };
        tracing::info!(listen = %address, "ui started");

        axum::serve(listener, self.router).with_graceful_shutdown(stop_signal).await?;

        Ok(())
    }
}
