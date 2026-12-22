use std::fmt;

use uuid::Uuid;

use crate::search::OrderId;
use crate::task::TaskId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WatchId(Uuid);

impl WatchId {
    pub fn new(id: Uuid) -> Self {
        Self(id)
    }

    pub fn uuid(self) -> Uuid {
        self.0
    }
}

impl fmt::Display for WatchId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchCadence {
    Hourly,
    Every6Hours,
    Every12Hours,
    Daily,
}

impl WatchCadence {
    pub fn all() -> [WatchCadence; 4] {
        [
            WatchCadence::Hourly,
            WatchCadence::Every6Hours,
            WatchCadence::Every12Hours,
            WatchCadence::Daily,
        ]
    }

    pub fn default_cadence() -> Self {
        WatchCadence::Every6Hours
    }

    pub fn name(self) -> &'static str {
        match self {
            WatchCadence::Hourly => "hourly",
            WatchCadence::Every6Hours => "every_6_hours",
            WatchCadence::Every12Hours => "every_12_hours",
            WatchCadence::Daily => "daily",
        }
    }

    pub fn words(self) -> &'static str {
        match self {
            WatchCadence::Hourly => "every hour",
            WatchCadence::Every6Hours => "every 6 hours",
            WatchCadence::Every12Hours => "every 12 hours",
            WatchCadence::Daily => "every day",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::all().into_iter().find(|cadence| cadence.name() == text)
    }

    pub fn cron(self) -> &'static str {
        match self {
            WatchCadence::Hourly => "0 * * * *",
            WatchCadence::Every6Hours => "0 */6 * * *",
            WatchCadence::Every12Hours => "0 */12 * * *",
            WatchCadence::Daily => "0 6 * * *",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchState {
    Pending,
    Running,
    Ending,
    Ended,
}

impl WatchState {
    pub fn name(self) -> &'static str {
        match self {
            WatchState::Pending => "pending",
            WatchState::Running => "running",
            WatchState::Ending => "ending",
            WatchState::Ended => "ended",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "pending" => Some(WatchState::Pending),
            "running" => Some(WatchState::Running),
            "ending" => Some(WatchState::Ending),
            "ended" => Some(WatchState::Ended),
            _ => None,
        }
    }

    pub fn is_active(self) -> bool {
        matches!(self, WatchState::Pending | WatchState::Running)
    }
}

// one listing search of a watched task, published at the broker on a cadence
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchSchedule {
    id: WatchId,
    task: TaskId,
    name: String,
    terms: String,
    cadence: WatchCadence,
    state: WatchState,
    current_order: Option<OrderId>,
    last_error: Option<String>,
    version: u32,
}

impl WatchSchedule {
    pub fn new(id: WatchId, task: TaskId, name: &str, terms: &str, cadence: WatchCadence) -> Self {
        Self {
            id,
            task,
            name: name.trim().to_owned(),
            terms: terms.to_owned(),
            cadence,
            state: WatchState::Pending,
            current_order: None,
            last_error: None,
            version: 1,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn restored(
        id: WatchId,
        task: TaskId,
        name: &str,
        terms: &str,
        cadence: WatchCadence,
        state: WatchState,
        current_order: Option<OrderId>,
        last_error: Option<String>,
        version: u32,
    ) -> Self {
        Self {
            id,
            task,
            name: name.to_owned(),
            terms: terms.to_owned(),
            cadence,
            state,
            current_order,
            last_error,
            version,
        }
    }

    pub fn id(&self) -> WatchId {
        self.id
    }

    pub fn task(&self) -> TaskId {
        self.task
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn terms(&self) -> &str {
        &self.terms
    }

    pub fn cadence(&self) -> WatchCadence {
        self.cadence
    }

    pub fn state(&self) -> WatchState {
        self.state
    }

    pub fn current_order(&self) -> Option<OrderId> {
        self.current_order
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    // the broker runs it: its newest look, and why the last one failed to open, if it did
    pub fn running(self, order: Option<OrderId>, last_error: Option<String>) -> Self {
        Self {
            state: WatchState::Running,
            current_order: order,
            last_error,
            version: self.version + 1,
            ..self
        }
    }

    // the broker is still to hear of the new cadence
    pub fn with_cadence(self, cadence: WatchCadence) -> Self {
        Self {
            cadence,
            state: WatchState::Pending,
            version: self.version + 1,
            ..self
        }
    }

    pub fn ending(self) -> Self {
        Self {
            state: WatchState::Ending,
            version: self.version + 1,
            ..self
        }
    }

    pub fn ended(self) -> Self {
        Self {
            state: WatchState::Ended,
            last_error: None,
            version: self.version + 1,
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cadences_have_their_cron_and_the_default_looks_every_six_hours() {
        let mut cadences = Vec::new();
        for cadence in WatchCadence::all() {
            assert_eq!(WatchCadence::parse(cadence.name()), Some(cadence));
            cadences.push((cadence.name(), cadence.words(), cadence.cron()));
        }

        assert_eq!(WatchCadence::default_cadence(), WatchCadence::Every6Hours);
        assert_eq!(
            cadences,
            vec![
                ("hourly", "every hour", "0 * * * *"),
                ("every_6_hours", "every 6 hours", "0 */6 * * *"),
                ("every_12_hours", "every 12 hours", "0 */12 * * *"),
                ("daily", "every day", "0 6 * * *"),
            ]
        );
    }
}
