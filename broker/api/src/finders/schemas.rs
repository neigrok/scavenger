use broker_actions::store::AsOf;
use broker_domain::finder::{Finder, FinderState};
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};

use crate::wire::wire_time;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FinderIn {
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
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
pub struct FindersQuery {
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
        let state = match finder.state() {
            FinderState::Registered => "registered",
            FinderState::Unregistered => "unregistered",
        };

        Self {
            id: finder.id().as_str().to_string(),
            title: finder.profile().title().to_string(),
            description: finder.profile().description().map(str::to_string),
            registered_at: wire_time(finder.registered_at()),
            state,
        }
    }
}

#[derive(Serialize)]
pub struct FinderAsOfOut {
    finder: FinderOut,
    events_seq: u64,
}

impl From<AsOf<Finder>> for FinderAsOfOut {
    fn from(finder: AsOf<Finder>) -> Self {
        Self {
            finder: FinderOut::from(finder.value()),
            events_seq: finder.events_seq().value(),
        }
    }
}
