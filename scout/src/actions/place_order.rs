use counterparty::placing::ids::OrderId;
use counterparty::placing::orders::{Content, NewOrder};
use counterparty::placing::port::{Broker, BrokerError};
use time::{Duration, OffsetDateTime};

use crate::domain::batch::{Batch, Write};
use crate::domain::numbers::OrderNumber;
use crate::domain::order::Order;
use crate::error::Error;
use crate::store::batches::CommitError;
use crate::store::database::Database;

// keeps an order before it is sent, so one whose answer is lost is found again and never placed twice
pub struct PlaceOrder<'a> {
    broker: &'a dyn Broker,
    database: &'a Database,
}

impl<'a> PlaceOrder<'a> {
    pub fn new(broker: &'a dyn Broker, database: &'a Database) -> Self {
        Self { broker, database }
    }

    pub async fn run(
        &self,
        id: OrderId,
        content: &str,
        open_for: Duration,
        now: OffsetDateTime,
    ) -> Result<Order, Error> {
        let sent = Content::typed(content.to_owned())
            .map_err(|error| Error::Terms(format!("its content {error}")))?;
        let new_order = NewOrder::new(id, now + open_for, sent);

        let number = self.keep(id, content, open_for, now).await?;

        let published = match self.broker.publish(&new_order).await {
            Err(BrokerError::Unreachable { .. }) => self.broker.publish(&new_order).await,
            answered => answered,
        };

        match published {
            Ok(read) => self.settle(number, |order| order.checked(&read, now)).await,
            Err(source @ BrokerError::Refused { .. }) if !source.is_outage() => {
                self.settle(number, |order| order.not_held(now)).await?;

                Err(Error::OrderRefused(source))
            }
            Err(source @ BrokerError::TokenRefused { .. }) => {
                self.settle(number, |order| order.not_held(now)).await?;

                Err(Error::OrderRefused(source))
            }
            Err(source) => Err(Error::Unconfirmed {
                order: number,
                source,
            }),
        }
    }

    async fn keep(
        &self,
        id: OrderId,
        content: &str,
        open_for: Duration,
        now: OffsetDateTime,
    ) -> Result<OrderNumber, Error> {
        loop {
            let number = self.database.orders().next_number().await?;
            let order = Order::new(number, id, content.to_owned(), now, now + open_for);

            let mut batch = Batch::new();
            batch.write(Write::NewOrder(order));
            match self.database.batches().commit(&batch).await {
                Ok(()) => return Ok(number),
                Err(CommitError::Outdated) => continue,
                Err(CommitError::Store(error)) => return Err(Error::Store(error)),
            }
        }
    }

    async fn settle(
        &self,
        number: OrderNumber,
        change: impl Fn(Order) -> Order,
    ) -> Result<Order, Error> {
        loop {
            let Some(order) = self.database.orders().find(number).await? else {
                return Err(Error::UnknownOrder(number));
            };
            let changed = change(order);

            let mut batch = Batch::new();
            batch.write(Write::ChangedOrder(changed.clone()));
            match self.database.batches().commit(&batch).await {
                Ok(()) => return Ok(changed),
                Err(CommitError::Outdated) => continue,
                Err(CommitError::Store(error)) => return Err(Error::Store(error)),
            }
        }
    }
}
