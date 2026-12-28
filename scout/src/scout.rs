use std::time::Duration;

use counterparty::placing::ids::OrderId;
use counterparty::placing::port::Broker;
use order_content::content::OrderContent;
use serde_json::json;
use time::OffsetDateTime;

use crate::actions::cancel_order::CancelOrder;
use crate::actions::confirm_seen::ConfirmSeen;
use crate::actions::place_order::PlaceOrder;
use crate::actions::read_items::{ReadItems, Reading};
use crate::actions::show_item::ShowItem;
use crate::actions::sync_order::SyncOrder;
use crate::answers::answer::Answer;
use crate::answers::items::told_items;
use crate::answers::orders::{told_order, told_orders};
use crate::answers::shown::told_item;
use crate::cli::{OpenArgs, Work};
use crate::error::Error;
use crate::home::Home;
use crate::store::database::Database;

// a scout at work: each command is an action, and what it came to is told as an answer
pub struct Scout<'a> {
    broker: &'a dyn Broker,
    database: &'a Database,
    home: &'a Home,
}

impl<'a> Scout<'a> {
    pub fn new(broker: &'a dyn Broker, database: &'a Database, home: &'a Home) -> Self {
        Self {
            broker,
            database,
            home,
        }
    }

    pub async fn run(
        &self,
        work: &Work,
        next_order: OrderId,
        now: OffsetDateTime,
    ) -> Result<Answer, Error> {
        match work {
            Work::Search(args) => self.place(next_order, &args.content()?, &args.open, now).await,
            Work::Market(args) => self.place(next_order, &args.content()?, &args.open, now).await,
            Work::Ask(args) => self.place(next_order, &args.content(), &args.open, now).await,
            Work::Again(args) => {
                let Some(earlier) = self.database.orders().find(args.order).await? else {
                    return Err(Error::UnknownOrder(args.order));
                };
                let open_for = time::Duration::minutes(args.open.minutes.into());
                let order = PlaceOrder::new(self.broker, self.database)
                    .run(next_order, earlier.content(), open_for, now)
                    .await?;

                Ok(told_order(&order, now))
            }
            Work::New(args) => {
                let read = ReadItems::new(self.broker, self.database)
                    .run(
                        Reading::Unseen,
                        args.order,
                        Duration::from_secs(args.wait),
                        now,
                    )
                    .await?;

                Ok(told_items(&read))
            }
            Work::List(args) => {
                let read = ReadItems::new(self.broker, self.database)
                    .run(Reading::Everything, args.order, Duration::ZERO, now)
                    .await?;

                Ok(told_items(&read))
            }
            Work::Seen(args) => {
                let confirmed = ConfirmSeen::new(self.database).run(args.cursor).await?;

                Ok(Answer::new("seen", "confirmed")
                    .with_opening(vec![format!(
                        "{confirmed} confirmed as seen, up to {}",
                        args.cursor
                    )])
                    .with_fact("confirmed", json!(confirmed))
                    .with_fact("cursor", json!(args.cursor.to_string())))
            }
            Work::Show(args) => {
                let shown = ShowItem::new(self.broker, self.database, self.home)
                    .run(args.item, args.files)
                    .await?;

                Ok(told_item(&shown, now))
            }
            Work::Orders => self.orders(now).await,
            Work::Cancel(args) => {
                let order =
                    CancelOrder::new(self.broker, self.database).run(args.order, now).await?;

                Ok(told_order(&order, now))
            }
        }
    }

    async fn place(
        &self,
        id: OrderId,
        content: &OrderContent,
        open: &OpenArgs,
        now: OffsetDateTime,
    ) -> Result<Answer, Error> {
        let open_for = time::Duration::minutes(open.minutes.into());
        let order = PlaceOrder::new(self.broker, self.database)
            .run(id, &content.json()?, open_for, now)
            .await?;

        Ok(told_order(&order, now))
    }

    async fn orders(&self, now: OffsetDateTime) -> Result<Answer, Error> {
        let mut orders = Vec::new();
        let mut trouble = None;
        for order in self.database.orders().all().await? {
            if trouble.is_some() {
                orders.push(order);
                continue;
            }

            match SyncOrder::new(self.broker, self.database).run(order.number(), now).await {
                Ok(synced) => orders.push(synced),
                Err(Error::Broker(error)) if error.is_outage() => {
                    trouble = Some(error);
                    orders.push(order);
                }
                Err(error) => return Err(error),
            }
        }

        Ok(told_orders(&orders, trouble.as_ref(), now))
    }
}
