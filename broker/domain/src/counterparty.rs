use time::OffsetDateTime;

use crate::batch::{Batch, Outcome, Write};
use crate::client::ClientId;
use crate::event::Event;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    title: String,
    description: Option<String>,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ProfileError {
    #[error("title must be 1 to 300 bytes long, not {0}")]
    TitleLength(usize),
}

impl Profile {
    pub fn new(title: String, description: Option<String>) -> Self {
        Self { title, description }
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CounterpartyState {
    Registered,
    Unregistered,
}

impl CounterpartyState {
    pub fn all() -> [CounterpartyState; 2] {
        [
            CounterpartyState::Registered,
            CounterpartyState::Unregistered,
        ]
    }

    pub fn name(self) -> &'static str {
        match self {
            CounterpartyState::Registered => "registered",
            CounterpartyState::Unregistered => "unregistered",
        }
    }

    pub fn from_name(name: &str) -> Option<CounterpartyState> {
        Self::all().into_iter().find(|state| state.name() == name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Counterparty {
    id: ClientId,
    profile: Profile,
    registered_at: OffsetDateTime,
    state: CounterpartyState,
}

impl Counterparty {
    pub fn new(
        id: ClientId,
        profile: Profile,
        registered_at: OffsetDateTime,
        state: CounterpartyState,
    ) -> Self {
        Self {
            id,
            profile,
            registered_at,
            state,
        }
    }

    pub fn id(&self) -> &ClientId {
        &self.id
    }

    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    pub fn registered_at(&self) -> OffsetDateTime {
        self.registered_at
    }

    pub fn state(&self) -> CounterpartyState {
        self.state
    }

    pub fn register(
        existing: Option<Counterparty>,
        id: ClientId,
        profile: Profile,
        now: OffsetDateTime,
    ) -> Result<Outcome<Counterparty>, ProfileError> {
        match &existing {
            Some(counterparty)
                if counterparty.state == CounterpartyState::Registered
                    && counterparty.profile == profile =>
            {
                return Ok(Outcome::new(counterparty.clone(), Batch::new()));
            }
            Some(_) | None => {}
        }

        if !(1..=300).contains(&profile.title.len()) {
            return Err(ProfileError::TitleLength(profile.title.len()));
        }

        let Some(counterparty) = existing else {
            let counterparty = Counterparty::new(id, profile, now, CounterpartyState::Registered);

            let mut batch = Batch::new();
            batch.write(Write::NewCounterparty(counterparty.clone()));
            batch.record(Event::CounterpartyRegistered(counterparty.clone()));

            return Ok(Outcome::new(counterparty, batch));
        };

        let registered = Counterparty {
            profile,
            state: CounterpartyState::Registered,
            ..counterparty
        };

        let mut batch = Batch::new();
        batch.write(Write::ChangedCounterparty(registered.clone()));
        batch.record(Event::CounterpartyRegistered(registered.clone()));

        Ok(Outcome::new(registered, batch))
    }

    pub fn unregister(self) -> Outcome<Counterparty> {
        if self.state == CounterpartyState::Unregistered {
            return Outcome::new(self, Batch::new());
        }

        let unregistered = Counterparty {
            state: CounterpartyState::Unregistered,
            ..self
        };

        let mut batch = Batch::new();
        batch.write(Write::ChangedCounterparty(unregistered.clone()));
        batch.record(Event::CounterpartyUnregistered(unregistered.clone()));

        Outcome::new(unregistered, batch)
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::{Counterparty, CounterpartyState, Profile, ProfileError};
    use crate::batch::Write;
    use crate::client::ClientId;
    use crate::event::Event;

    #[test]
    fn a_counterparty_keeps_its_first_registration_through_changes_and_returns() {
        let jane = ClientId::new("jane".to_string());
        let first_seen = datetime!(2026-01-01 9:00 UTC);
        let later = datetime!(2026-01-02 9:00 UTC);
        let cars = Profile::new("Cars in Dubai".to_string(), None);
        let sofas = Profile::new("Sofas in Dubai".to_string(), Some("Big sofas".to_string()));

        let (registered, registration) =
            Counterparty::register(None, jane.clone(), cars.clone(), first_seen)
                .unwrap()
                .into_parts();
        let (repeated, repeat) =
            Counterparty::register(Some(registered.clone()), jane.clone(), cars, later)
                .unwrap()
                .into_parts();
        let (changed, change) =
            Counterparty::register(Some(repeated), jane.clone(), sofas.clone(), later)
                .unwrap()
                .into_parts();
        let (gone, leaving) = changed.clone().unregister().into_parts();
        let (still_gone, leaving_again) = gone.clone().unregister().into_parts();
        let (back, returning) =
            Counterparty::register(Some(still_gone), jane.clone(), sofas.clone(), later)
                .unwrap()
                .into_parts();

        let registered_again = Counterparty::new(
            jane.clone(),
            sofas.clone(),
            first_seen,
            CounterpartyState::Registered,
        );
        let unregistered =
            Counterparty::new(jane, sofas, first_seen, CounterpartyState::Unregistered);
        assert_eq!(changed, registered_again);
        assert_eq!(back, registered_again);
        assert_eq!(gone, unregistered);

        let batches = [
            registration,
            repeat,
            change,
            leaving,
            leaving_again,
            returning,
        ]
        .map(|batch| {
            let writes = batch.writes().to_vec();
            let events = batch.events().to_vec();
            (writes, events)
        });
        assert_eq!(
            batches,
            [
                (
                    vec![Write::NewCounterparty(registered.clone())],
                    vec![Event::CounterpartyRegistered(registered)]
                ),
                (vec![], vec![]),
                (
                    vec![Write::ChangedCounterparty(registered_again.clone())],
                    vec![Event::CounterpartyRegistered(registered_again.clone())]
                ),
                (
                    vec![Write::ChangedCounterparty(unregistered.clone())],
                    vec![Event::CounterpartyUnregistered(unregistered)]
                ),
                (vec![], vec![]),
                (
                    vec![Write::ChangedCounterparty(registered_again.clone())],
                    vec![Event::CounterpartyRegistered(registered_again)]
                ),
            ]
        );
    }

    #[test]
    fn a_title_fits_in_300_bytes_when_a_counterparty_registers() {
        let jane = ClientId::new("jane".to_string());
        let now = datetime!(2026-01-01 9:00 UTC);
        let register = |title: String| {
            let profile = Profile::new(title, None);
            let outcome = Counterparty::register(None, jane.clone(), profile, now)?;
            Ok(outcome.value().profile().title().len())
        };

        let titles = [String::new(), "a".repeat(300), "a".repeat(301)].map(register);

        assert_eq!(
            titles,
            [
                Err(ProfileError::TitleLength(0)),
                Ok(300),
                Err(ProfileError::TitleLength(301))
            ]
        );
    }
}
