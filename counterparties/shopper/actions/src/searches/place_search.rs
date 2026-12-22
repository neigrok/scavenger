use std::collections::HashMap;

use counterparty::placing::counterparties::CounterpartyState;
use counterparty::placing::ids::OrderId as BrokerOrderId;
use counterparty::placing::orders::{Content, NewOrder};
use counterparty::placing::port::{Broker, Window};
use serde_json::{Map, Value, json};
use shopper_domain::batch::{Batch, Write};
use shopper_domain::market::Segment;
use shopper_domain::search::{CounterpartyId, SearchState};
use shopper_domain::task::TaskId;
use shopper_domain::task_search::{Sought, TaskSearch};
use time::{Duration, OffsetDateTime};
use tracing::warn;

use crate::repositories::{Batches, StoreError, TaskSearchRepository};
use crate::tasks::order_id;

#[derive(Debug, thiserror::Error)]
pub enum PlaceError {
    #[error("the search can't be an order: {0}")]
    Content(String),
    #[error("the broker can't take the order: {0}")]
    Broker(String),
    #[error(transparent)]
    Store(#[from] StoreError),
}

pub struct PlaceSearch<'a> {
    searches: &'a dyn TaskSearchRepository,
    batches: &'a dyn Batches,
    broker: &'a dyn Broker,
}

impl<'a> PlaceSearch<'a> {
    const ACTIVE_FOR: Duration = Duration::minutes(15);

    pub fn new(
        searches: &'a dyn TaskSearchRepository,
        batches: &'a dyn Batches,
        broker: &'a dyn Broker,
    ) -> Self {
        Self {
            searches,
            batches,
            broker,
        }
    }

    pub async fn listings(
        &self,
        task: TaskId,
        call_id: &str,
        name: &str,
        terms: &str,
        now: OffsetDateTime,
    ) -> Result<TaskSearch, PlaceError> {
        let content = Content::typed(terms.to_owned())
            .map_err(|error| PlaceError::Content(error.to_string()))?;
        let sought = Sought::Listings {
            name: name.trim().to_owned(),
            terms: terms.to_owned(),
        };

        self.place(task, call_id, sought, content, now).await
    }

    pub async fn market(
        &self,
        task: TaskId,
        call_id: &str,
        segment_json: &str,
        now: OffsetDateTime,
    ) -> Result<TaskSearch, PlaceError> {
        let mut content = serde_json::from_str::<Map<String, Value>>(segment_json)
            .map_err(|error| PlaceError::Content(error.to_string()))?;
        content.insert("answer".to_owned(), json!("market"));
        let content = Content::typed(Value::Object(content).to_string())
            .map_err(|error| PlaceError::Content(error.to_string()))?;
        let sought = Sought::Market {
            segment: Segment::new(segment_json),
        };

        self.place(task, call_id, sought, content, now).await
    }

    pub async fn report(
        &self,
        task: TaskId,
        call_id: &str,
        about: &str,
        questions: &[String],
        now: OffsetDateTime,
    ) -> Result<TaskSearch, PlaceError> {
        let content = json!({
            "answer": "report",
            "want": about.trim(),
            "extra": { "questions": questions },
        })
        .to_string();
        let content =
            Content::typed(content).map_err(|error| PlaceError::Content(error.to_string()))?;
        let sought = Sought::Report {
            about: about.trim().to_owned(),
            questions: questions.to_vec(),
            reports: Vec::new(),
        };

        self.place(task, call_id, sought, content, now).await
    }

    async fn place(
        &self,
        task: TaskId,
        call_id: &str,
        sought: Sought,
        content: Content,
        now: OffsetDateTime,
    ) -> Result<TaskSearch, PlaceError> {
        let order = order_id(task, call_id);
        let search = match self.searches.find(order).await? {
            Some(placed) if placed.state() != SearchState::Due => return Ok(placed),
            Some(due) => due,
            None => {
                let search = TaskSearch::new(order, task, sought, now);
                let mut batch = Batch::new();
                batch.write(Write::NewSearch(search.clone()));
                self.batches
                    .commit(&batch)
                    .await
                    .map_err(|error| StoreError::new("keep a search", &error.to_string()))?;
                search
            }
        };

        let new_order = NewOrder::new(
            BrokerOrderId::new(order.uuid()),
            now + Self::ACTIVE_FOR,
            content,
        );
        let published = match self.broker.publish(&new_order).await {
            Ok(published) => published,
            Err(error) => {
                self.keep(search, |search| search.failed(now)).await?;
                return Err(PlaceError::Broker(error.to_string()));
            }
        };

        // the order is out whether or not the broker names who it went to
        let registered = self
            .broker
            .counterparties(Some(CounterpartyState::Registered), Window::new(0, 100))
            .await;
        let titles = match &registered {
            Ok(registered) => registered
                .items()
                .iter()
                .map(|counterparty| (counterparty.id().as_str(), counterparty.title()))
                .collect(),
            Err(error) => {
                warn!(%error, "a search's counterparties go by their ids");
                HashMap::new()
            }
        };
        let offered = published
            .offers()
            .iter()
            .map(|offer| {
                let counterparty = offer.counterparty().as_str();
                let title = titles.get(counterparty).copied().unwrap_or(counterparty);
                (CounterpartyId::new(counterparty), title.to_owned())
            })
            .collect::<Vec<_>>();

        Ok(self.keep(search, |search| search.asked(&offered)).await?)
    }

    // the broker's log may tell of the search before it is kept as placed: the change is made again on what it says
    async fn keep(
        &self,
        mut search: TaskSearch,
        change: impl Fn(TaskSearch) -> TaskSearch,
    ) -> Result<TaskSearch, StoreError> {
        loop {
            let changed = change(search.clone());
            let mut batch = Batch::new();
            batch.write(Write::ChangedSearch(changed.clone()));

            match self.batches.commit(&batch).await {
                Ok(()) => return Ok(changed),
                Err(error) if error.is_outdated() => {
                    let Some(fresh) = self.searches.find(search.order()).await? else {
                        return Ok(changed);
                    };
                    search = fresh;
                }
                Err(error) => {
                    return Err(StoreError::new("keep a placed search", &error.to_string()));
                }
            }
        }
    }
}
