use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OrderId(Uuid);

impl OrderId {
    pub fn new(id: Uuid) -> Self {
        Self(id)
    }
    pub fn uuid(self) -> Uuid {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CounterpartyId(String);

impl CounterpartyId {
    pub fn new(id: &str) -> Self {
        Self(id.to_owned())
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceState {
    Asked,
    Looking,
    Done,
    Failing { reason: String },
    NotForThis { reason: String },
}

impl SourceState {
    pub fn words(&self) -> String {
        match self {
            SourceState::Asked => "asked".to_owned(),
            SourceState::Looking => "looking".to_owned(),
            SourceState::Done => "done".to_owned(),
            SourceState::Failing { reason } => format!("failing: {reason}"),
            SourceState::NotForThis { reason } => format!("not for this: {reason}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    counterparty: CounterpartyId,
    title: String,
    state: SourceState,
    // how it looks and what it can't tell, as it said when it took the order
    says: Option<String>,
}

impl Source {
    pub fn new(counterparty: CounterpartyId, title: &str, state: SourceState) -> Self {
        Self {
            counterparty,
            title: title.to_owned(),
            state,
            says: None,
        }
    }

    pub fn with_title(self, title: &str) -> Self {
        Self {
            title: title.to_owned(),
            ..self
        }
    }

    pub fn with_state(self, state: SourceState) -> Self {
        Self { state, ..self }
    }

    pub fn with_says(self, says: Option<String>) -> Self {
        Self { says, ..self }
    }

    pub fn is_done(&self) -> bool {
        match self.state {
            SourceState::Done | SourceState::NotForThis { .. } => true,
            SourceState::Asked | SourceState::Looking | SourceState::Failing { .. } => false,
        }
    }
    pub fn counterparty(&self) -> &CounterpartyId {
        &self.counterparty
    }
    pub fn title(&self) -> &str {
        &self.title
    }
    pub fn state(&self) -> &SourceState {
        &self.state
    }

    pub fn says(&self) -> Option<&str> {
        self.says.as_deref()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchState {
    Due,
    Open,
    Closed,
    Failed,
}
