use time::OffsetDateTime;

use crate::placing::ids::{ClientId, OrderId, ScheduleId};
use crate::placing::orders::Content;

#[derive(Clone, Debug)]
pub struct Schedule {
    id: ScheduleId,
    owner: ClientId,
    terms: ScheduleTerms,
    phase: SchedulePhase,
    current_order: Option<OrderId>,
    last_error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ScheduleTerms {
    template: Content,
    cron: String,
    active_for: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchedulePhase {
    Running { next_fire_at: OffsetDateTime },
    Paused,
    Ended,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleMove {
    Change,
    Pause,
    Resume,
    End,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unmovable {
    NotOwner(ClientId),
    Ended,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleState {
    Running,
    Paused,
    Ended,
}

impl Schedule {
    pub fn new(
        id: ScheduleId,
        owner: ClientId,
        terms: ScheduleTerms,
        phase: SchedulePhase,
        current_order: Option<OrderId>,
        last_error: Option<String>,
    ) -> Self {
        Self {
            id,
            owner,
            terms,
            phase,
            current_order,
            last_error,
        }
    }

    pub fn id(&self) -> ScheduleId {
        self.id
    }

    pub fn owner(&self) -> &ClientId {
        &self.owner
    }

    pub fn terms(&self) -> &ScheduleTerms {
        &self.terms
    }

    pub fn phase(&self) -> SchedulePhase {
        self.phase
    }

    pub fn state(&self) -> ScheduleState {
        match self.phase {
            SchedulePhase::Running { .. } => ScheduleState::Running,
            SchedulePhase::Paused => ScheduleState::Paused,
            SchedulePhase::Ended => ScheduleState::Ended,
        }
    }

    pub fn current_order(&self) -> Option<OrderId> {
        self.current_order
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    pub fn movable_by(&self, client: &ClientId) -> Result<(), Unmovable> {
        if &self.owner != client {
            return Err(Unmovable::NotOwner(self.owner.clone()));
        }

        match self.phase {
            SchedulePhase::Running { .. } | SchedulePhase::Paused => Ok(()),
            SchedulePhase::Ended => Err(Unmovable::Ended),
        }
    }

    pub fn moves_by(&self, client: &ClientId) -> Vec<ScheduleMove> {
        match (self.movable_by(client), self.phase) {
            (Err(_), _) => Vec::new(),
            (Ok(()), SchedulePhase::Running { .. }) => {
                vec![ScheduleMove::Change, ScheduleMove::Pause, ScheduleMove::End]
            }
            (Ok(()), SchedulePhase::Paused) => {
                vec![
                    ScheduleMove::Change,
                    ScheduleMove::Resume,
                    ScheduleMove::End,
                ]
            }
            (Ok(()), SchedulePhase::Ended) => unreachable!("an ended schedule can't be moved"),
        }
    }

    pub fn is_failing(&self) -> bool {
        self.state() == ScheduleState::Running && self.last_error.is_some()
    }
}

impl ScheduleTerms {
    pub fn new(template: Content, cron: String, active_for: String) -> Self {
        Self {
            template,
            cron,
            active_for,
        }
    }

    pub fn template(&self) -> &Content {
        &self.template
    }

    pub fn cron(&self) -> &str {
        &self.cron
    }

    pub fn active_for(&self) -> &str {
        &self.active_for
    }
}

impl ScheduleState {
    pub fn all() -> [ScheduleState; 3] {
        [
            ScheduleState::Running,
            ScheduleState::Paused,
            ScheduleState::Ended,
        ]
    }

    pub fn parsed(name: &str) -> Option<ScheduleState> {
        Self::all().into_iter().find(|state| state.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            ScheduleState::Running => "running",
            ScheduleState::Paused => "paused",
            ScheduleState::Ended => "ended",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScheduleFilter {
    state: Option<ScheduleState>,
    owner: Option<ClientId>,
}

impl ScheduleFilter {
    pub fn new(state: Option<ScheduleState>, owner: Option<ClientId>) -> Self {
        Self { state, owner }
    }

    pub fn by_owner(owner: ClientId) -> Self {
        Self {
            owner: Some(owner),
            ..Self::default()
        }
    }

    pub fn is_empty(&self) -> bool {
        self.pairs().is_empty()
    }

    pub fn pairs(&self) -> Vec<(&'static str, String)> {
        [
            ("state", self.state.map(|state| state.name().to_string())),
            (
                "owner",
                self.owner.as_ref().map(|owner| owner.as_str().to_string()),
            ),
        ]
        .into_iter()
        .filter_map(|(name, value)| value.map(|value| (name, value)))
        .collect()
    }
}
