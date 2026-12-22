use std::collections::HashMap;

use counterparty::placing::counterparties::CounterpartyState;
use counterparty::placing::ids::OrderId as BrokerOrderId;
use counterparty::placing::orders::{Content, NewOrder};
use counterparty::placing::port::{Broker, Window};
use serde_json::{Map, Value, json};
use shopper_domain::batch::{Batch, Write};
use shopper_domain::market::Segment;
use shopper_domain::search::CounterpartyId;
use shopper_domain::task::TaskId;
use shopper_domain::task_search::{Sought, TaskSearch};
use time::OffsetDateTime;

use crate::repositories::{Batches, CommitError, StoreError, TaskSearchRepository};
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
        self.listings_until(
            task,
            call_id,
            name,
            terms,
            now + time::Duration::minutes(15),
            None,
            now,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn listings_until(
        &self,
        task: TaskId,
        call_id: &str,
        name: &str,
        terms: &str,
        active_until: OffsetDateTime,
        watch_until: Option<OffsetDateTime>,
        now: OffsetDateTime,
    ) -> Result<TaskSearch, PlaceError> {
        let content = Content::typed(terms.to_owned())
            .map_err(|error| PlaceError::Content(error.to_string()))?;
        let sought = Sought::Listings {
            name: name.trim().to_owned(),
            terms: terms.to_owned(),
        };
        self.place(
            task,
            call_id,
            sought,
            content,
            active_until,
            watch_until,
            now,
        )
        .await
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
        self.place(
            task,
            call_id,
            sought,
            content,
            now + time::Duration::minutes(15),
            None,
            now,
        )
        .await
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
        self.place(
            task,
            call_id,
            sought,
            content,
            now + time::Duration::minutes(15),
            None,
            now,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn place(
        &self,
        task: TaskId,
        call_id: &str,
        sought: Sought,
        content: Content,
        active_until: OffsetDateTime,
        watch_until: Option<OffsetDateTime>,
        now: OffsetDateTime,
    ) -> Result<TaskSearch, PlaceError> {
        let order = order_id(task, call_id);
        let search = match self.searches.find(order).await? {
            Some(existing) => {
                if existing.state() != shopper_domain::search::SearchState::Due {
                    return Ok(existing);
                }
                existing
            }
            None => {
                let mut search = TaskSearch::new(order, task, sought, now);
                if let Some(until) = watch_until {
                    search = search.with_watch_until(until);
                }
                let mut batch = Batch::new();
                batch.write(Write::NewSearch(search.clone()));
                self.batches
                    .commit(&batch)
                    .await
                    .map_err(|error| StoreError::new("keep a search", &error.to_string()))?;
                search
            }
        };

        let published = match self
            .broker
            .publish(&NewOrder::new(
                BrokerOrderId::new(search.order().uuid()),
                active_until,
                content,
            ))
            .await
        {
            Ok(published) => published,
            Err(error) => {
                let failed = search.failed(now);
                let mut batch = Batch::new();
                batch.write(Write::ChangedSearch(failed));
                let _ = self.batches.commit(&batch).await;
                return Err(PlaceError::Broker(error.to_string()));
            }
        };

        let counterparties = self
            .broker
            .counterparties(Some(CounterpartyState::Registered), Window::new(0, 100))
            .await
            .map_err(|error| PlaceError::Broker(error.to_string()))?;
        let titles = counterparties
            .items()
            .iter()
            .map(|counterparty| (counterparty.id().as_str(), counterparty.title()))
            .collect::<HashMap<_, _>>();
        let offered = published
            .offers()
            .iter()
            .map(|offer| {
                let counterparty = offer.counterparty().as_str();
                let title = titles.get(counterparty).copied().unwrap_or(counterparty);
                (CounterpartyId::new(counterparty), title.to_owned())
            })
            .collect::<Vec<_>>();
        let asked = search.asked(&offered);
        let mut batch = Batch::new();
        batch.write(Write::ChangedSearch(asked.clone()));
        match self.batches.commit(&batch).await {
            Ok(()) => Ok(asked),
            Err(CommitError::OutdatedSearch(_)) => {
                Ok(self.searches.find(order).await?.unwrap_or(asked))
            }
            Err(error) => Err(StoreError::new("keep a placed search", &error.to_string()).into()),
        }
    }
}
