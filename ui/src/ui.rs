use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post};
use axum::{Router, middleware};
use counterparty::placing::port::Broker;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tokio_util::sync::CancellationToken;

use crate::clock::Clock;
use crate::live::follower::{FollowedLog, Follower};
use crate::new_ids::NewIds;
use crate::origins::UiOrigins;
use crate::routes::get_asset::get_asset;
use crate::routes::get_file::get_file;
use crate::routes::get_findings::get_findings;
use crate::routes::get_health::get_health;
use crate::routes::get_live_findings::get_live_findings;
use crate::routes::get_live_log::get_live_log;
use crate::routes::get_log::get_log;
use crate::routes::get_new_order::get_new_order;
use crate::routes::get_new_schedule::get_new_schedule;
use crate::routes::get_order::get_order;
use crate::routes::get_orders::get_orders;
use crate::routes::get_schedule::get_schedule;
use crate::routes::get_schedule_edit::get_schedule_edit;
use crate::routes::get_schedule_end::get_schedule_end;
use crate::routes::get_schedules::get_schedules;
use crate::routes::inputs::refuse_unknown_hosts;
use crate::routes::not_found::not_found;
use crate::routes::post_order_cancel::post_order_cancel;
use crate::routes::post_orders::post_orders;
use crate::routes::post_schedule::post_schedule;
use crate::routes::post_schedule_end::post_schedule_end;
use crate::routes::post_schedule_pause::post_schedule_pause;
use crate::routes::post_schedule_resume::post_schedule_resume;
use crate::routes::post_schedules::post_schedules;
use crate::startup_error::StartupError;

#[derive(Clone)]
pub struct UiState {
    broker: Arc<dyn Broker>,
    log: Arc<FollowedLog>,
    clock: Arc<dyn Clock>,
    new_ids: Arc<dyn NewIds>,
    origins: Arc<UiOrigins>,
    stopping: CancellationToken,
}

impl UiState {
    pub fn broker(&self) -> &dyn Broker {
        &*self.broker
    }

    pub fn log(&self) -> &Arc<FollowedLog> {
        &self.log
    }

    pub fn clock(&self) -> &dyn Clock {
        &*self.clock
    }

    pub fn new_ids(&self) -> &dyn NewIds {
        &*self.new_ids
    }

    pub fn origins(&self) -> &UiOrigins {
        &self.origins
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
        clock: Arc<dyn Clock>,
        new_ids: Arc<dyn NewIds>,
        origins: Arc<UiOrigins>,
        stopping: CancellationToken,
    ) -> Self {
        Self {
            state: UiState {
                broker,
                log,
                clock,
                new_ids,
                origins,
                stopping,
            },
        }
    }

    pub fn router(&self) -> Router {
        let largest_form = 4 * 1024 * 1024;

        Router::new()
            .route("/", get(get_findings))
            .route("/live/findings", get(get_live_findings))
            .route("/live/log", get(get_live_log))
            .route("/log", get(get_log))
            .route(
                "/orders",
                get(get_orders).post(post_orders).layer(DefaultBodyLimit::max(largest_form)),
            )
            .route("/orders/new", get(get_new_order))
            .route("/orders/{id}", get(get_order))
            .route("/orders/{id}/cancel", post(post_order_cancel))
            .route(
                "/schedules",
                get(get_schedules).post(post_schedules).layer(DefaultBodyLimit::max(largest_form)),
            )
            .route("/schedules/new", get(get_new_schedule))
            .route(
                "/schedules/{id}",
                get(get_schedule).post(post_schedule).layer(DefaultBodyLimit::max(largest_form)),
            )
            .route("/schedules/{id}/edit", get(get_schedule_edit))
            .route("/schedules/{id}/pause", post(post_schedule_pause))
            .route("/schedules/{id}/resume", post(post_schedule_resume))
            .route(
                "/schedules/{id}/end",
                get(get_schedule_end).post(post_schedule_end),
            )
            .route("/files/{order}/{n}/{*name}", get(get_file))
            .route("/assets/{name}", get(get_asset))
            .route_layer(middleware::from_fn_with_state(
                self.state.clone(),
                refuse_unknown_hosts,
            ))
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
