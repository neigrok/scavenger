use std::collections::HashMap;

use counterparty::placing::counterparties::CounterpartyState;
use counterparty::placing::orders::{Answer, OrderRead};
use counterparty::placing::port::{Broker, Window};
use shopper_domain::search::{CounterpartyId, Source, SourceState};
use tracing::warn;

// who an order went to, by the titles people know them by, and how each stands to it by now
pub struct ReadSources<'a> {
    broker: &'a dyn Broker,
}

impl<'a> ReadSources<'a> {
    pub fn new(broker: &'a dyn Broker) -> Self {
        Self { broker }
    }

    // the order is out whether or not the broker names who it went to
    pub async fn run(&self, order: &OrderRead) -> Vec<Source> {
        let registered = self
            .broker
            .counterparties(Some(CounterpartyState::Registered), Window::new(0, 100))
            .await;
        let titles = match &registered {
            Ok(registered) => registered
                .items()
                .iter()
                .map(|counterparty| (counterparty.id().as_str(), counterparty.title()))
                .collect(),
            Err(error) => {
                warn!(%error, "a search's counterparties go by their ids");
                HashMap::new()
            }
        };

        order
            .offers()
            .iter()
            .map(|offer| {
                let id = offer.counterparty().as_str();
                let title = titles.get(id).copied().unwrap_or(id);
                let answered = offer.answered();
                let reason = answered.and_then(|answered| answered.reason()).map(str::to_owned);
                let missed = offer.looked().map(|looked| looked.missed().map(str::to_owned));

                let (state, says) = match (answered.map(|answered| answered.answer()), missed) {
                    (None, _) => (SourceState::Asked, None),
                    (Some(Answer::No), _) => {
                        let reason = reason.unwrap_or_default();
                        (SourceState::NotForThis { reason }, None)
                    }
                    (Some(Answer::Yes), None) => (SourceState::Looking, reason),
                    (Some(Answer::Yes), Some(None)) => (SourceState::Done, reason),
                    (Some(Answer::Yes), Some(Some(missed))) => {
                        (SourceState::Failing { reason: missed }, reason)
                    }
                };

                Source::new(CounterpartyId::new(id), title, state).with_says(says)
            })
            .collect()
    }
}
