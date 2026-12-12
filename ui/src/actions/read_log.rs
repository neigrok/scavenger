use axum::http::StatusCode;

use crate::broker::ids::Seq;
use crate::broker::log::{Cursor, LogStretch};
use crate::broker::port::{Broker, BrokerError};

pub struct ReadLog<'a> {
    broker: &'a dyn Broker,
}

impl<'a> ReadLog<'a> {
    pub fn new(broker: &'a dyn Broker) -> Self {
        Self { broker }
    }

    pub async fn run(&self, upto: Option<Seq>, length: u64) -> Result<LogStretch, BrokerError> {
        let end = self.broker.log_end().await?;
        let upto = match upto {
            Some(upto) => upto.min(end.after()),
            None => end.after(),
        };
        let after = Seq::new(upto.value().saturating_sub(length));

        let mut events = Vec::new();
        let mut cursor = Cursor::new(after, end.log_id().clone());
        while cursor.after() < upto {
            let (read, next) = self.broker.events(&cursor, length as usize).await?.into_parts();
            if next.after() <= cursor.after() {
                return Err(BrokerError::Unreadable {
                    path: "/events".to_string(),
                    status: StatusCode::OK,
                    reason: format!(
                        "the log ends at {} yet holds nothing after {}",
                        upto.value(),
                        cursor.after().value()
                    ),
                });
            }
            events.extend(read.into_iter().filter(|event| event.seq() <= upto));
            cursor = next;
        }

        Ok(LogStretch::new(events, after, upto, end))
    }
}
