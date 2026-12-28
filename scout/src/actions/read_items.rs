use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use counterparty::placing::port::{Broker, BrokerError};
use time::OffsetDateTime;
use tokio::time::Instant;

use crate::actions::sync_order::SyncOrder;
use crate::domain::conditions::Conditions;
use crate::domain::item::{Item, News};
use crate::domain::numbers::{Cursor, OrderNumber};
use crate::domain::order::Order;
use crate::error::Error;
use crate::store::database::Database;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    // what was not confirmed as seen
    Unseen,
    Everything,
}

// some items, and how well they were looked for
pub struct ItemsRead {
    pub reading: Reading,
    pub orders: Vec<Order>,
    // those that fit what was asked before those that don't
    pub items: Vec<ItemRead>,
    // confirms these items as seen; none when there is nothing to confirm
    pub cursor: Option<Cursor>,
    // why the broker couldn't be asked now, so all this is as of the last time it could
    pub trouble: Option<BrokerError>,
    pub read_at: OffsetDateTime,
}

pub struct ItemRead {
    pub item: Item,
    // what of it breaks the conditions it was asked by; nothing when it fits
    pub misfits: Vec<String>,
}

pub struct ReadItems<'a> {
    broker: &'a dyn Broker,
    database: &'a Database,
}

impl<'a> ReadItems<'a> {
    const LOOKS_EVERY: Duration = Duration::from_secs(2);

    pub fn new(broker: &'a dyn Broker, database: &'a Database) -> Self {
        Self { broker, database }
    }

    // waits, as long as it is told to, until every source is through with the orders
    pub async fn run(
        &self,
        reading: Reading,
        scope: Option<OrderNumber>,
        wait: Duration,
        now: OffsetDateTime,
    ) -> Result<ItemsRead, Error> {
        let started = Instant::now();
        let mut asked = self.asked(scope).await?;

        let trouble = loop {
            let mut waits = false;
            let mut trouble = None;
            for number in &asked {
                match SyncOrder::new(self.broker, self.database)
                    .run(*number, now + started.elapsed())
                    .await
                {
                    Ok(order) => waits |= !order.is_in(),
                    Err(Error::Broker(error)) if error.is_outage() => {
                        trouble = Some(error);
                        break;
                    }
                    Err(error) => return Err(error),
                }
            }

            if trouble.is_some() || !waits || started.elapsed() >= wait {
                break trouble;
            }
            tokio::time::sleep(Self::LOOKS_EVERY.min(wait - started.elapsed())).await;
        };

        let items = self.database.items();
        let read = match reading {
            Reading::Unseen => items.unseen(scope).await?,
            Reading::Everything => items.told(scope).await?,
        };
        let cursor = match reading {
            Reading::Unseen => read.last().map(|item| Cursor::new(scope, item.latest().number())),
            Reading::Everything => None,
        };

        if scope.is_none() && reading == Reading::Unseen {
            asked.extend(read.iter().flat_map(Item::orders));
        }
        let orders = self.database.orders().all().await?;
        let conditions = orders
            .iter()
            .filter(|order| scope.is_none_or(|scope| scope == order.number()))
            .map(|order| (order.number(), Conditions::new(order.content())))
            .collect::<BTreeMap<_, _>>();
        let orders = orders.into_iter().filter(|order| asked.contains(&order.number())).collect();

        let mut items = read
            .into_iter()
            // an ad that changed and changed back says what it said when it was seen
            .filter(|item| reading == Reading::Everything || item.news() != News::Seen)
            .map(|item| {
                let asked_by = item.orders().iter().filter_map(|order| conditions.get(order));
                let misfits = asked_by.map(|asked| asked.broken_by(item.latest()));
                // found by several orders, it need fit only one of them
                let misfits = misfits.min_by_key(Vec::len).unwrap_or_default();

                ItemRead { item, misfits }
            })
            .collect::<Vec<_>>();
        items.sort_by_key(|read| !read.misfits.is_empty());

        Ok(ItemsRead {
            reading,
            orders,
            items,
            cursor,
            trouble,
            read_at: now + started.elapsed(),
        })
    }

    // the order asked for, or else each that may still bring something and the last one placed
    async fn asked(&self, scope: Option<OrderNumber>) -> Result<BTreeSet<OrderNumber>, Error> {
        if let Some(number) = scope {
            return Ok(BTreeSet::from([number]));
        }

        let orders = self.database.orders().all().await?;
        let last = orders.last().map(Order::number);
        let open = orders.iter().filter(|order| !order.is_settled()).map(Order::number);

        Ok(open.chain(last).collect())
    }
}
