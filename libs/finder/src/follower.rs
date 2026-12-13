use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc;
use tracing::warn;

use crate::broker::{Broker, BrokerError, Event, Registered, Seq};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Followed {
    Event(Event),
    // the log the cursor belonged to is gone: the finder registered again, and these are its offers now
    Registered(Registered),
}

pub struct Follower {
    broker: Arc<dyn Broker>,
    after: Seq,
    pause: Duration,
}

impl Follower {
    pub fn new(broker: Arc<dyn Broker>, after: Seq) -> Self {
        Self {
            broker,
            after,
            pause: Duration::from_secs(5),
        }
    }

    pub async fn run(mut self, followed: mpsc::Sender<Followed>) {
        loop {
            match self.broker.feed(self.after).await {
                Ok(feed) => {
                    self.after = feed.after();

                    for event in feed.events() {
                        if followed.send(Followed::Event(event.clone())).await.is_err() {
                            return;
                        }
                    }
                }
                Err(BrokerError::CursorUnknown { message }) => {
                    warn!(
                        message,
                        "the broker's log changed, so the finder registers again"
                    );

                    match self.broker.register().await {
                        Ok(registered) => {
                            self.after = registered.after();

                            if followed.send(Followed::Registered(registered)).await.is_err() {
                                return;
                            }
                        }
                        Err(error) => {
                            warn!(%error, "the finder can't register again yet");
                            tokio::time::sleep(self.pause).await;
                        }
                    }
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
    use crate::broker::{Feed, OrderId};
    use crate::testing::FakeBroker;

    #[tokio::test]
    async fn a_cursor_the_broker_forgot_registers_the_finder_again_and_passes_on_its_offers() {
        let order = OrderId::new(Uuid::from_u128(1));
        let broker = Arc::new(FakeBroker::new());

        broker.offers.lock().await.push(order);
        broker.feeds.lock().await.extend([
            Ok(Feed::new(Seq::new(10), vec![Event::Ended(order)])),
            Err(BrokerError::CursorUnknown {
                message: "the log 0f8e is not this database's".to_owned(),
            }),
        ]);

        let (sender, mut followed) = mpsc::channel(8);
        tokio::spawn(Follower::new(broker.clone(), Seq::new(0)).run(sender));

        let first = followed.recv().await.unwrap();
        let second = followed.recv().await.unwrap();

        assert_eq!(first, Followed::Event(Event::Ended(order)));
        assert_eq!(
            second,
            Followed::Registered(Registered::new(Seq::new(7), vec![order]))
        );
        assert_eq!(
            *broker.feeds_after.lock().await,
            [Seq::new(0), Seq::new(10), Seq::new(7)]
        );
    }
}
