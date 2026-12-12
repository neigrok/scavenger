use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::routing::get;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tokio_util::sync::CancellationToken;

use crate::broker::port::Broker;
use crate::live::follower::{FollowedLog, Follower};
use crate::routes::get_asset::get_asset;
use crate::routes::get_file::get_file;
use crate::routes::get_findings::get_findings;
use crate::routes::get_health::get_health;
use crate::routes::get_live_findings::get_live_findings;
use crate::routes::get_order::get_order;
use crate::routes::get_orders::get_orders;
use crate::routes::not_found::not_found;
use crate::startup_error::StartupError;

#[derive(Clone)]
pub struct UiState {
    broker: Arc<dyn Broker>,
    log: Arc<FollowedLog>,
    stopping: CancellationToken,
}

impl UiState {
    pub fn broker(&self) -> &dyn Broker {
        &*self.broker
    }

    pub fn log(&self) -> &Arc<FollowedLog> {
        &self.log
    }

    pub fn stopping(&self) -> &CancellationToken {
        &self.stopping
    }
}

pub struct Ui {
    state: UiState,
}

impl Ui {
    pub fn new(
        broker: Arc<dyn Broker>,
        log: Arc<FollowedLog>,
        stopping: CancellationToken,
    ) -> Self {
        Self {
            state: UiState {
                broker,
                log,
                stopping,
            },
        }
    }

    pub fn router(&self) -> Router {
        Router::new()
            .route("/", get(get_findings))
            .route("/live/findings", get(get_live_findings))
            .route("/orders", get(get_orders))
            .route("/orders/{id}", get(get_order))
            .route("/files/{order}/{n}/{*name}", get(get_file))
            .route("/assets/{name}", get(get_asset))
            .route("/health", get(get_health))
            .fallback(not_found)
            .with_state(self.state.clone())
    }

    pub async fn serve(self, address: SocketAddr) -> Result<(), StartupError> {
        let listener = TcpListener::bind(address)
            .await
            .map_err(|source| StartupError::Listen { address, source })?;

        let mut terminate = signal(SignalKind::terminate()).map_err(StartupError::StopSignals)?;
        let stopping = self.state.stopping.clone();
        let stop_signal = async move {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
            tracing::info!("ui stopping");
            stopping.cancel();
        };

        let follower = Follower::new(
            self.state.broker.clone(),
            self.state.log.clone(),
            self.state.stopping.clone(),
        );
        let following = tokio::spawn(follower.run());
        tracing::info!(listen = %address, "ui started");

        axum::serve(listener, self.router()).with_graceful_shutdown(stop_signal).await?;
        match following.await {
            Ok(()) => {}
            Err(error) => tracing::error!(%error, "the UI's log follower ended abnormally"),
        }

        Ok(())
    }
}
