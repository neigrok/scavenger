use broker_actions::finders::finder_with_offers::FinderWithOffers;
use broker_actions::store::AsOf;
use broker_domain::finder::{Finder, FinderState};
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};

use crate::wire::{TextIn, wire_time};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FinderIn {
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
pub enum FinderStateIn {
    Registered,
    Unregistered,
}

impl From<FinderStateIn> for FinderState {
    fn from(state: FinderStateIn) -> Self {
        match state {
            FinderStateIn::Registered => FinderState::Registered,
            FinderStateIn::Unregistered => FinderState::Unregistered,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FindersQueryIn {
    pub state: Option<FinderStateIn>,
    pub offset: Option<u64>,
    pub limit: Option<u64>,
}

#[derive(Serialize)]
pub struct FinderOut {
    id: String,
    title: String,
    description: Option<String>,
    registered_at: String,
    state: &'static str,
}

impl From<&Finder> for FinderOut {
    fn from(finder: &Finder) -> Self {
        Self {
            id: finder.id().as_str().to_string(),
            title: finder.profile().title().to_string(),
            description: finder.profile().description().map(str::to_string),
            registered_at: wire_time(finder.registered_at()),
            state: finder.state().name(),
        }
    }
}

#[derive(Serialize)]
pub struct FinderAsOfOut {
    finder: FinderOut,
    active_offers: Vec<String>,
    events_seq: u64,
}

impl From<AsOf<FinderWithOffers>> for FinderAsOfOut {
    fn from(found: AsOf<FinderWithOffers>) -> Self {
        let value = found.value();

        Self {
            finder: FinderOut::from(value.finder()),
            active_offers: value.active_offers().iter().map(|id| id.value().to_string()).collect(),
            events_seq: found.events_seq().value(),
        }
    }
}
