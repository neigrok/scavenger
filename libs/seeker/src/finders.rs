use time::OffsetDateTime;

use crate::ids::ClientId;

// a finder as the broker lists it: who looks for things, and where
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finder {
    id: ClientId,
    title: String,
    description: Option<String>,
    registered_at: OffsetDateTime,
    state: FinderState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FinderState {
    Registered,
    Unregistered,
}

impl Finder {
    pub fn new(
        id: ClientId,
        title: String,
        description: Option<String>,
        registered_at: OffsetDateTime,
        state: FinderState,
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

    pub fn state(&self) -> FinderState {
        self.state
    }
}

impl FinderState {
    pub fn all() -> [FinderState; 2] {
        [FinderState::Registered, FinderState::Unregistered]
    }

    pub fn parsed(name: &str) -> Option<FinderState> {
        Self::all().into_iter().find(|state| state.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            FinderState::Registered => "registered",
            FinderState::Unregistered => "unregistered",
        }
    }
}
