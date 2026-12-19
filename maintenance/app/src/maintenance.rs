use std::net::SocketAddr;
use std::sync::Arc;

use async_trait::async_trait;
use axum::Router;
use maintenance_actions::chat::OperatorChat;
use maintenance_actions::repositories::{Batches, CommitError};
use maintenance_api::identity::Clients;
use maintenance_api::router::{ApiState, Stores, router};
use maintenance_chat::telegram::TelegramInbox;
use maintenance_docker::engine::DockerEngine;
use maintenance_domain::batch::Batch;
use maintenance_store::Database;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use crate::error::Error;
use crate::listen::Listen;
use crate::watch::keep_watch;

// the operator's chat, kept for every service: what they tell and ask comes over HTTP, what the operator says
// comes from the bot
pub struct Maintenance {
    stores: Stores,
    chat: Arc<dyn OperatorChat>,
    router: Router,
}

impl Maintenance {
    pub fn new(database: &Database, chat: Arc<dyn OperatorChat>, clients: Clients) -> Self {
        let bell = Arc::new(Notify::new());
        let batches = RingingBatches::new(Arc::new(database.batches()), bell.clone());
        let stores = Stores {
            questions: Arc::new(database.questions()),
            said: Arc::new(database.said()),
            commands: Arc::new(database.commands()),
            batches: Arc::new(batches),
        };
        let router = router(ApiState::new(clients, stores.clone(), chat.clone(), bell));

        Self {
            stores,
            chat,
            router,
        }
    }

    pub fn router(&self) -> Router {
        self.router.clone()
    }

    pub fn listen(&self) -> Listen {
        Listen::new(self.stores.clone(), self.chat.clone())
    }

    // the engine, when there is one, is watched for the services' troubles
    pub async fn serve(
        self,
        address: SocketAddr,
        inbox: TelegramInbox,
        engine: Option<DockerEngine>,
    ) -> Result<(), Error> {
        let listener =
            TcpListener::bind(address).await.map_err(|source| Error::Listen { address, source })?;

        let mut terminate = signal(SignalKind::terminate()).map_err(Error::Signals)?;
        let shutdown = CancellationToken::new();
        let stopping = shutdown.clone();
        let stop_signal = async move {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
            tracing::info!("maintenance stopping");
            stopping.cancel();
        };

        let listening = tokio::spawn(self.listen().run(inbox, shutdown.clone()));
        let watching = engine
            .map(|engine| tokio::spawn(keep_watch(engine, self.chat.clone(), shutdown.clone())));
        tracing::info!(listen = %address, "maintenance started");

        let served = axum::serve(listener, self.router).with_graceful_shutdown(stop_signal).await;
        shutdown.cancel();
        listening.await.ok();
        if let Some(watching) = watching {
            watching.await.ok();
        }

        served.map_err(Error::Serve)
    }
}

// rings the bell after every batch kept, so a service waiting for what the operator says hears of it at once
struct RingingBatches {
    batches: Arc<dyn Batches>,
    bell: Arc<Notify>,
}

impl RingingBatches {
    fn new(batches: Arc<dyn Batches>, bell: Arc<Notify>) -> Self {
        Self { batches, bell }
    }
}

#[async_trait]
impl Batches for RingingBatches {
    async fn commit(&self, batch: &Batch) -> Result<(), CommitError> {
        self.batches.commit(batch).await?;

        if !batch.writes().is_empty() {
            self.bell.notify_waiters();
        }

        Ok(())
    }
}
