use std::collections::VecDeque;
use std::convert::Infallible;
use std::sync::Arc;

use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use counterparty::placing::ids::{LogId, Seq};
use counterparty::placing::log::LoggedEvent;
use maud::Markup;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::live::follower::FollowedLog;
use crate::live::recent_events::Since;

pub trait LiveView: Send + Sync {
    fn item(&self, event: &LoggedEvent) -> Option<Markup>;
}

pub struct LiveStream {
    log: Arc<FollowedLog>,
    changes: watch::Receiver<()>,
    stopping: CancellationToken,
    view: Box<dyn LiveView>,
    log_id: Option<LogId>,
    starts: u64,
    seen: Seq,
    ready: VecDeque<Event>,
    ended: bool,
}

impl LiveStream {
    pub fn new(
        log: Arc<FollowedLog>,
        stopping: CancellationToken,
        view: Box<dyn LiveView>,
        log_id: Option<LogId>,
        since: Seq,
    ) -> Self {
        let changes = log.changes();
        let starts = log.starts();

        Self {
            log,
            changes,
            stopping,
            view,
            log_id,
            starts,
            seen: since,
            ready: VecDeque::new(),
            ended: false,
        }
    }

    pub fn into_response(self) -> Response {
        let messages = futures_util::stream::unfold(self, |mut stream| async move {
            let message = stream.next_message().await?;
            Some((Ok::<_, Infallible>(message), stream))
        });

        Sse::new(messages).keep_alive(KeepAlive::default()).into_response()
    }

    pub async fn next_message(&mut self) -> Option<Event> {
        loop {
            if let Some(message) = self.ready.pop_front() {
                return Some(message);
            }
            if self.ended {
                return None;
            }

            if let Some(cursor) = self.log.cursor() {
                let log_id = self.log_id.get_or_insert_with(|| cursor.log_id().clone());

                match self.log.since(self.seen, log_id, self.starts) {
                    Since::Missed => {
                        self.ready.push_back(Event::default().event("missed").data("missed"));
                        self.ended = true;
                    }
                    Since::Events(events) => {
                        let mut last_sent = None;
                        for event in &events {
                            let Some(item) = self.view.item(event) else {
                                continue;
                            };
                            let message = Event::default()
                                .event("item")
                                .id(event.seq().value().to_string())
                                .data(item.into_string());
                            self.ready.push_back(message);
                            last_sent = Some(event.seq());
                        }

                        match events.last().map(LoggedEvent::seq) {
                            Some(last) if Some(last) != last_sent => {
                                let seen =
                                    Event::default().event("seen").id(last.value().to_string());
                                self.ready.push_back(seen);
                                self.seen = last;
                            }
                            Some(last) => self.seen = last,
                            None => {}
                        }
                    }
                }
            }
            if !self.ready.is_empty() {
                continue;
            }

            tokio::select! {
                _ = self.stopping.cancelled() => return None,
                changed = self.changes.changed() => {
                    if changed.is_err() {
                        return None;
                    }
                }
            }
        }
    }
}
