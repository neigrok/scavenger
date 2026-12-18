use counterparty::placing::ids::Seq;
use counterparty::placing::log::{Cursor, LoggedEvent};
use counterparty::placing::port::{Broker, BrokerError, Window};

#[derive(Debug, thiserror::Error)]
pub enum ReadLogError {
    #[error(transparent)]
    Broker(#[from] BrokerError),
    #[error(
        "the broker's log {log} ends at seq {end}, yet its read after seq {after} came back empty"
    )]
    Stalled { log: String, after: u64, end: u64 },
}

pub struct ReadLog<'a> {
    broker: &'a dyn Broker,
}

impl<'a> ReadLog<'a> {
    pub fn new(broker: &'a dyn Broker) -> Self {
        Self { broker }
    }

    pub async fn run(
        &self,
        end: &Cursor,
        window: Window,
    ) -> Result<Vec<LoggedEvent>, ReadLogError> {
        let upto = Seq::new(window.offset() + window.limit());

        let mut events = Vec::new();
        let mut cursor = Cursor::new(Seq::new(window.offset()), end.log_id().clone());
        while cursor.after() < upto {
            let page = self.broker.events(&cursor, window.limit() as usize).await?;
            let (read, next) = page.into_parts();
            if next.after() <= cursor.after() {
                return Err(ReadLogError::Stalled {
                    log: end.log_id().as_str().to_string(),
                    after: cursor.after().value(),
                    end: end.after().value(),
                });
            }

            events.extend(read.into_iter().filter(|event| event.seq() <= upto));
            cursor = next;
        }

        Ok(events)
    }
}
