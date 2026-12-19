use std::sync::Arc;

use axum::http::{Method, Uri};
use axum::{Router, middleware};
use maintenance_actions::chat::OperatorChat;
use maintenance_actions::repositories::{
    Batches, CommandRepository, QuestionRepository, SaidRepository,
};
use tokio::sync::Notify;

use crate::api_error::{ApiError, ErrorCode};
use crate::identity::{Clients, authenticate};
use crate::{commands, health, notes, questions, said};

// the repositories the routes read and write
#[derive(Clone)]
pub struct Stores {
    pub questions: Arc<dyn QuestionRepository>,
    pub said: Arc<dyn SaidRepository>,
    pub commands: Arc<dyn CommandRepository>,
    pub batches: Arc<dyn Batches>,
}

#[derive(Clone)]
pub struct ApiState {
    clients: Clients,
    stores: Stores,
    chat: Arc<dyn OperatorChat>,
    bell: Arc<Notify>,
}

impl ApiState {
    // the bell rings whenever the operator says something
    pub fn new(
        clients: Clients,
        stores: Stores,
        chat: Arc<dyn OperatorChat>,
        bell: Arc<Notify>,
    ) -> Self {
        Self {
            clients,
            stores,
            chat,
            bell,
        }
    }

    pub fn clients(&self) -> &Clients {
        &self.clients
    }

    pub fn questions(&self) -> &dyn QuestionRepository {
        &*self.stores.questions
    }

    pub fn said(&self) -> &dyn SaidRepository {
        &*self.stores.said
    }

    pub fn commands(&self) -> &dyn CommandRepository {
        &*self.stores.commands
    }

    pub fn batches(&self) -> &dyn Batches {
        &*self.stores.batches
    }

    pub fn chat(&self) -> &dyn OperatorChat {
        &*self.chat
    }

    pub fn bell(&self) -> &Notify {
        &self.bell
    }
}

pub fn router(state: ApiState) -> Router {
    let authentication = middleware::from_fn_with_state(state.clone(), authenticate);
    let authenticated = Router::new()
        .merge(notes::routes::routes())
        .merge(questions::routes::routes())
        .merge(said::routes::routes())
        .merge(commands::routes::routes())
        .layer(authentication);

    authenticated
        .merge(health::routes::routes())
        .fallback(no_route)
        .method_not_allowed_fallback(no_route)
        .with_state(state)
}

pub async fn no_route(method: Method, uri: Uri) -> ApiError {
    ApiError::new(
        ErrorCode::NotFound,
        format!("no route for {method} {}", uri.path()),
    )
}
