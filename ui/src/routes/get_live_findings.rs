use std::collections::VecDeque;
use std::convert::Infallible;
use std::sync::Arc;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use tokio::sync::watch;

use crate::broker::findings::FindingFilter;
use crate::broker::ids::Seq;
use crate::broker::log::{EventKind, LoggedEvent};
use crate::live::follower::FollowedLog;
use crate::live::recent_events::Since;
use crate::routes::inputs::{FindingsQueryIn, QueryIn};
use crate::ui::UiState;
use crate::views::finding_card::finding_card;
use crate::views::trouble::trouble;

pub async fn get_live_findings(
    State(state): State<UiState>,
    headers: HeaderMap,
    QueryIn(query): QueryIn<FindingsQueryIn>,
) -> Response {
    let filter = match query.filter() {
        Ok(filter) => filter,
        Err(error) => {
            return trouble(
                StatusCode::BAD_REQUEST,
                "This address can't be read",
                &error.to_string(),
            );
        }
    };
    let last_event_id = headers
        .get("last-event-id")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok());
    let Some(since) = last_event_id.or(query.since) else {
        let detail = "a live page names the seq it was drawn at, as since";
        return trouble(
            StatusCode::BAD_REQUEST,
            "This address can't be read",
            detail,
        );
    };

    let live = LiveFindings::new(state.log().clone(), filter, Seq::new(since));
    let messages = futures_util::stream::unfold(live, |mut live| async move {
        let message = live.next_message().await?;
        Some((Ok::<_, Infallible>(message), live))
    });

    Sse::new(messages).keep_alive(KeepAlive::default()).into_response()
}

pub struct LiveFindings {
    log: Arc<FollowedLog>,
    changes: watch::Receiver<()>,
    filter: FindingFilter,
    seen: Seq,
    era: u64,
    ready: VecDeque<Event>,
    ended: bool,
}

impl LiveFindings {
    pub fn new(log: Arc<FollowedLog>, filter: FindingFilter, since: Seq) -> Self {
        let changes = log.changes();
        let era = log.era();

        Self {
            log,
            changes,
            filter,
            seen: since,
            era,
            ready: VecDeque::new(),
            ended: false,
        }
    }

    pub async fn next_message(&mut self) -> Option<Event> {
        loop {
            if let Some(message) = self.ready.pop_front() {
                return Some(message);
            }
            if self.ended {
                return None;
            }

            match self.log.since(self.seen, self.era) {
                Since::Missed => {
                    self.ready.push_back(Event::default().event("missed").data("missed"));
                    self.ended = true;
                }
                Since::Events(events) => self.take(events),
            }
            if !self.ready.is_empty() {
                continue;
            }

            tokio::select! {
                _ = self.log.stopping().cancelled() => return None,
                changed = self.changes.changed() => {
                    if changed.is_err() {
                        return None;
                    }
                }
            }
        }
    }

    fn take(&mut self, events: Vec<LoggedEvent>) {
        let Some(last) = events.last().map(LoggedEvent::seq) else {
            return;
        };

        let mut last_sent = None;
        for event in events {
            match event.kind() {
                EventKind::FindingPosted(posted) if self.filter.admits(posted) => {
                    let card = finding_card(&posted.finding(event.seq()));
                    let message = Event::default()
                        .event("finding")
                        .id(event.seq().value().to_string())
                        .data(card.into_string());
                    self.ready.push_back(message);
                    last_sent = Some(event.seq());
                }
                EventKind::FindingPosted(_) | EventKind::Other(_) => {}
            }
        }
        if last_sent != Some(last) {
            self.ready.push_back(Event::default().event("seen").id(last.value().to_string()));
        }

        self.seen = last;
    }
}
