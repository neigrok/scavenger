use std::time::Duration;

use tokio::sync::mpsc;
use tracing::{info, warn};

use crate::taking::broker::{Broker, BrokerError, Event, Registered, Seq};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Followed {
    Event(Event),
    // the counterparty registered, as it starts or once the log it followed is gone: these are its offers now
    Registered(Registered),
}

// registers the counterparty and follows the broker's log from there; a log that changes under it is registered
// for again, so its offers stand for whatever the counterparty missed
pub struct Follower<'a> {
    broker: &'a dyn Broker,
    after: Option<Seq>,
    pause: Duration,
}

impl<'a> Follower<'a> {
    pub fn new(broker: &'a dyn Broker) -> Self {
        Self {
            broker,
            after: None,
            pause: Duration::from_secs(5),
        }
    }

    pub async fn run(mut self, followed: mpsc::Sender<Followed>) {
        loop {
            let Some(after) = self.after else {
                match self.broker.register().await {
                    Ok(registered) => {
                        info!(
                            offers = registered.offers().len(),
                            "registered with the broker"
                        );

                        self.after = Some(registered.after());

                        if followed.send(Followed::Registered(registered)).await.is_err() {
                            return;
                        }
                    }
                    Err(error) => {
                        warn!(%error, "the counterparty can't register yet");
                        tokio::time::sleep(self.pause).await;
                    }
                }

                continue;
            };

            match self.broker.feed(after).await {
                Ok(feed) => {
                    self.after = Some(feed.after());

                    for event in feed.events() {
                        if followed.send(Followed::Event(event.clone())).await.is_err() {
                            return;
                        }
                    }
                }
                Err(BrokerError::CursorUnknown { message }) => {
                    warn!(
                        message,
                        "the broker's log changed, so the counterparty registers again"
                    );

                    self.after = None;
                }
                Err(error) => {
                    warn!(%error, "the log can't be read yet");
                    tokio::time::sleep(self.pause).await;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::taking::broker::{Feed, OrderId};
    use crate::taking::testing::FakeBroker;

    #[tokio::test]
    async fn the_counterparty_registers_and_registers_again_once_the_broker_forgets_its_cursor() {
        let order = OrderId::new(Uuid::from_u128(1));
        let broker = FakeBroker::new();

        broker.offers.lock().await.push(order);
        broker.feeds.lock().await.extend([
            Ok(Feed::new(Seq::new(10), vec![Event::Ended(order)])),
            Err(BrokerError::CursorUnknown {
                message: "the log 0f8e is not this database's".to_owned(),
            }),
        ]);

        let (sender, mut followed) = mpsc::channel(8);
        let mut received = Vec::new();

        tokio::select! {
            () = Follower::new(&broker).run(sender) => {}
            () = async {
                while received.len() < 3 {
                    received.push(followed.recv().await.unwrap());
                }
            } => {}
        }

        let registered = Followed::Registered(Registered::new(Seq::new(7), vec![order]));

        assert_eq!(
            received,
            [
                registered.clone(),
                Followed::Event(Event::Ended(order)),
                registered
            ]
        );
        assert_eq!(
            *broker.feeds_after.lock().await,
            [Seq::new(7), Seq::new(10), Seq::new(7)]
        );
    }
}
