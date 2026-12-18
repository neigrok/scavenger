use broker_actions::counterparties::counterparty_with_offers::CounterpartyWithOffers;
use broker_actions::store::AsOf;
use broker_domain::counterparty::{Counterparty, CounterpartyState};
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};

use crate::wire::{TextIn, wire_time};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CounterpartyIn {
    pub title: TextIn,
    #[serde(default)]
    pub description: Option<TextIn>,
    #[serde(default, rename = "id")]
    _id: Option<IgnoredAny>,
    #[serde(default, rename = "registered_at")]
    _registered_at: Option<IgnoredAny>,
    #[serde(default, rename = "state")]
    _state: Option<IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CounterpartyStateIn {
    Registered,
    Unregistered,
}

impl From<CounterpartyStateIn> for CounterpartyState {
    fn from(state: CounterpartyStateIn) -> Self {
        match state {
            CounterpartyStateIn::Registered => CounterpartyState::Registered,
            CounterpartyStateIn::Unregistered => CounterpartyState::Unregistered,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CounterpartiesQueryIn {
    pub state: Option<CounterpartyStateIn>,
    pub offset: Option<u64>,
    pub limit: Option<u64>,
}

#[derive(Serialize)]
pub struct CounterpartyOut {
    id: String,
    title: String,
    description: Option<String>,
    registered_at: String,
    state: &'static str,
}

impl From<&Counterparty> for CounterpartyOut {
    fn from(counterparty: &Counterparty) -> Self {
        Self {
            id: counterparty.id().as_str().to_string(),
            title: counterparty.profile().title().to_string(),
            description: counterparty.profile().description().map(str::to_string),
            registered_at: wire_time(counterparty.registered_at()),
            state: counterparty.state().name(),
        }
    }
}

#[derive(Serialize)]
pub struct CounterpartyAsOfOut {
    counterparty: CounterpartyOut,
    active_offers: Vec<String>,
    events_seq: u64,
}

impl From<AsOf<CounterpartyWithOffers>> for CounterpartyAsOfOut {
    fn from(found: AsOf<CounterpartyWithOffers>) -> Self {
        let value = found.value();

        Self {
            counterparty: CounterpartyOut::from(value.counterparty()),
            active_offers: value.active_offers().iter().map(|id| id.value().to_string()).collect(),
            events_seq: found.events_seq().value(),
        }
    }
}
