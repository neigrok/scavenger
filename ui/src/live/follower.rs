use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::broker::ids::{LogId, Seq};
use crate::broker::log::{Cursor, EventPage};
use crate::broker::port::{Broker, BrokerError};
use crate::live::recent_events::{RecentEvents, Since};

pub struct FollowedLog {
    recent: Mutex<RecentEvents>,
    changed: watch::Sender<()>,
    stopping: CancellationToken,
}

impl FollowedLog {
    pub fn new(capacity: usize, stopping: CancellationToken) -> Self {
        Self {
            recent: Mutex::new(RecentEvents::new(capacity)),
            changed: watch::Sender::new(()),
            stopping,
        }
    }

    fn recent(&self) -> MutexGuard<'_, RecentEvents> {
        self.recent.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn cursor(&self) -> Option<Cursor> {
        self.recent().cursor().cloned()
    }

    pub fn era(&self) -> u64 {
        self.recent().era()
    }

    pub fn since(&self, seq: Seq, era: u64) -> Since {
        self.recent().since(seq, era)
    }

    pub fn changes(&self) -> watch::Receiver<()> {
        self.changed.subscribe()
    }

    pub fn stopping(&self) -> &CancellationToken {
        &self.stopping
    }

    pub fn start(&self, end: Seq) {
        self.recent().start(end);
        self.changed.send_replace(());
    }

    pub fn append(&self, page: EventPage) {
        self.recent().append(page);
        self.changed.send_replace(());
    }

    pub fn restart(&self, end: Seq, log_id: LogId) {
        self.recent().restart(end, log_id);
        self.changed.send_replace(());
    }
}

pub struct Follower {
    broker: Arc<dyn Broker>,
    log: Arc<FollowedLog>,
}

impl Follower {
    pub fn new(broker: Arc<dyn Broker>, log: Arc<FollowedLog>) -> Self {
        Self { broker, log }
    }

    pub async fn run(self) {
        let mut failing = false;

        loop {
            let followed = tokio::select! {
                _ = self.log.stopping().cancelled() => return,
                followed = self.follow() => followed,
            };

            match followed {
                Ok(()) if failing => {
                    tracing::info!("following the broker's log again");
                    failing = false;
                }
                Ok(()) => {}
                Err(error) => {
                    if !failing {
                        tracing::warn!(%error, "can't follow the broker's log; retrying every 2 s");
                    }
                    failing = true;

                    tokio::select! {
                        _ = self.log.stopping().cancelled() => return,
                        _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                    }
                }
            }
        }
    }

    pub async fn follow(&self) -> Result<(), BrokerError> {
        let Some(cursor) = self.log.cursor() else {
            let end = self.broker.log_end().await?;
            self.log.start(end);
            return Ok(());
        };

        match self.broker.events(&cursor).await {
            Ok(page) => self.log.append(page),
            Err(BrokerError::CursorUnknown { last_seq, log_id }) => {
                tracing::warn!(
                    after = cursor.after().value(),
                    end = last_seq.value(),
                    log_id = log_id.as_str(),
                    "the broker's log isn't the one the UI was reading; following it from its end"
                );
                self.log.restart(last_seq, log_id);
            }
            Err(error) => return Err(error),
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use async_trait::async_trait;

    use super::*;
    use crate::broker::findings::{FileDownload, Finding, FindingFilter};
    use crate::broker::ids::{ClientId, FileName, OrderId};
    use crate::broker::log::{EventKind, LoggedEvent};
    use crate::broker::port::{Connection, Listed, Window};

    struct ScriptedLog {
        connection: Connection,
        reads: Mutex<VecDeque<Result<EventPage, BrokerError>>>,
        cursors: Mutex<Vec<(u64, Option<String>)>>,
    }

    #[async_trait]
    impl Broker for ScriptedLog {
        fn connection(&self) -> &Connection {
            &self.connection
        }

        async fn log_end(&self) -> Result<Seq, BrokerError> {
            Ok(Seq::new(10))
        }

        async fn events(&self, cursor: &Cursor) -> Result<EventPage, BrokerError> {
            let log_id = cursor.log_id().map(|log_id| log_id.as_str().to_string());
            self.cursors.lock().unwrap().push((cursor.after().value(), log_id));

            self.reads.lock().unwrap().pop_front().unwrap()
        }

        async fn findings(
            &self,
            _: &FindingFilter,
            _: Window,
        ) -> Result<Listed<Finding>, BrokerError> {
            unreachable!("the follower reads only the log")
        }

        async fn file(
            &self,
            _: OrderId,
            _: u64,
            _: &FileName,
        ) -> Result<FileDownload, BrokerError> {
            unreachable!("the follower reads only the log")
        }
    }

    fn page(seqs: &[u64], log_id: &str) -> EventPage {
        let events: Vec<_> = seqs
            .iter()
            .map(|seq| {
                LoggedEvent::new(
                    Seq::new(*seq),
                    EventKind::Other("order.published".to_string()),
                )
            })
            .collect();
        let next_after = seqs.last().copied().unwrap_or(0);

        EventPage::new(
            events,
            Cursor::new(Seq::new(next_after), Some(LogId::new(log_id.to_string()))),
        )
    }

    fn seqs(since: Since) -> Option<Vec<u64>> {
        match since {
            Since::Events(events) => Some(events.iter().map(|event| event.seq().value()).collect()),
            Since::Missed => None,
        }
    }

    #[tokio::test]
    async fn follows_the_log_from_its_end_and_from_the_end_of_a_log_it_wasnt_reading() {
        let broker = Arc::new(ScriptedLog {
            connection: Connection::new(
                "http://broker.test/".parse().unwrap(),
                ClientId::new("ui-seeker".to_string()),
            ),
            reads: Mutex::new(VecDeque::from([
                Ok(page(&[11, 12], "big-log")),
                Err(BrokerError::CursorUnknown {
                    last_seq: Seq::new(3),
                    log_id: LogId::new("new-log".to_string()),
                }),
                Ok(page(&[4], "new-log")),
            ])),
            cursors: Mutex::new(Vec::new()),
        });
        let log = Arc::new(FollowedLog::new(1000, CancellationToken::new()));
        let follower = Follower::new(broker.clone(), log.clone());

        follower.follow().await.unwrap();
        follower.follow().await.unwrap();
        let before_restart = seqs(log.since(Seq::new(10), 0));
        follower.follow().await.unwrap();
        follower.follow().await.unwrap();

        assert_eq!(
            *broker.cursors.lock().unwrap(),
            [
                (10, None),
                (12, Some("big-log".to_string())),
                (3, Some("new-log".to_string()))
            ]
        );
        assert_eq!(before_restart, Some(vec![11, 12]));
        assert_eq!(seqs(log.since(Seq::new(12), 0)), None);
        assert_eq!(seqs(log.since(Seq::new(3), 1)), Some(vec![4]));
    }
}
