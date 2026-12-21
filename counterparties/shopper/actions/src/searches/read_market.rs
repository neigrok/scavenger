use counterparty::placing::port::Broker;
use shopper_domain::market::Segment;
use shopper_domain::task::TaskId;
use shopper_domain::task_search::{Sought, TaskSearch};
use time::OffsetDateTime;

use crate::findings::Findings;
use crate::repositories::{Batches, MarketRepository, StoreError};
use crate::searches::place_search::{PlaceError, PlaceSearch};
use crate::tasks::TaskTables;

pub enum MarketRead {
    Told(String),
    Asked(TaskSearch),
}

#[derive(Debug, thiserror::Error)]
pub enum ReadMarketError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Broker(#[from] counterparty::placing::port::BrokerError),
    #[error(transparent)]
    Place(#[from] PlaceError),
}

pub struct ReadMarket<'a> {
    tables: TaskTables<'a>,
    markets: &'a dyn MarketRepository,
    batches: &'a dyn Batches,
    broker: &'a dyn Broker,
}

impl<'a> ReadMarket<'a> {
    pub fn new(
        tables: TaskTables<'a>,
        markets: &'a dyn MarketRepository,
        batches: &'a dyn Batches,
        broker: &'a dyn Broker,
    ) -> Self {
        Self {
            tables,
            markets,
            batches,
            broker,
        }
    }

    pub async fn run(
        &self,
        task: TaskId,
        call_id: &str,
        segment_json: &str,
        now: OffsetDateTime,
    ) -> Result<MarketRead, ReadMarketError> {
        let segment = Segment::new(segment_json);
        let markets = self.markets.by_segments(&[segment.id()]).await?;
        let fresh = markets.iter().filter(|market| market.is_fresh(now)).collect::<Vec<_>>();
        if !fresh.is_empty() {
            let findings = Findings::new(self.broker);
            let mut told = Vec::new();
            for market in fresh {
                let Some(text) = findings.market(market).await? else {
                    continue;
                };
                let lines = text.lines_within(None, None).join("\n");
                told.push(format!(
                    "Market of {}, told by {} on {}:\n{}\n\n{}",
                    segment.json(),
                    market.counterparty().as_str(),
                    market.told_at().date(),
                    text.header(),
                    lines
                ));
            }
            if !told.is_empty() {
                return Ok(MarketRead::Told(told.join("\n\n---\n\n")));
            }
        }

        let searches = self.tables.searches.by_task(task).await?;
        let already = searches.iter().find(|search| {
            search.is_open()
                && matches!(
                    search.sought(),
                    Sought::Market { segment: asked } if asked.id() == segment.id()
                )
        });
        if let Some(search) = already {
            return Ok(MarketRead::Asked(search.clone()));
        }

        let placed = PlaceSearch::new(self.tables.searches, self.batches, self.broker)
            .market(task, call_id, segment_json, now)
            .await?;
        Ok(MarketRead::Asked(placed))
    }
}
