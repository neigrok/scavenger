use time::OffsetDateTime;

use crate::placing::ids::ClientId;

// a counterparty as the broker lists it: who looks for things, and where
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Counterparty {
    id: ClientId,
    title: String,
    description: Option<String>,
    registered_at: OffsetDateTime,
    state: CounterpartyState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CounterpartyState {
    Registered,
    Unregistered,
}

impl Counterparty {
    pub fn new(
        id: ClientId,
        title: String,
        description: Option<String>,
        registered_at: OffsetDateTime,
        state: CounterpartyState,
    ) -> Self {
        Self {
            id,
            title,
            description,
            registered_at,
            state,
        }
    }

    pub fn id(&self) -> &ClientId {
        &self.id
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    pub fn registered_at(&self) -> OffsetDateTime {
        self.registered_at
    }

    pub fn state(&self) -> CounterpartyState {
        self.state
    }
}

impl CounterpartyState {
    pub fn all() -> [CounterpartyState; 2] {
        [
            CounterpartyState::Registered,
            CounterpartyState::Unregistered,
        ]
    }

    pub fn parsed(name: &str) -> Option<CounterpartyState> {
        Self::all().into_iter().find(|state| state.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            CounterpartyState::Registered => "registered",
            CounterpartyState::Unregistered => "unregistered",
        }
    }
}
