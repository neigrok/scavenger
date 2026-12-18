use std::sync::{Mutex, PoisonError};

use async_trait::async_trait;
use researcher_domain::conclusion::Researched;
use researcher_domain::dossier::Dossier;
use time::OffsetDateTime;
use tokio::sync::Mutex as AsyncMutex;

use crate::clock::Clock;
use crate::researcher::{ResearchError, Researcher};

// answers each round as it was told to, in turn, and keeps every dossier it read
pub struct FakeResearcher {
    answers: AsyncMutex<Vec<Researched>>,
    pub dossiers: AsyncMutex<Vec<Dossier>>,
}

impl FakeResearcher {
    pub fn new(answers: Vec<Researched>) -> Self {
        Self {
            answers: AsyncMutex::new(answers),
            dossiers: AsyncMutex::default(),
        }
    }
}

#[async_trait]
impl Researcher for FakeResearcher {
    async fn research(&self, dossier: &Dossier) -> Result<Researched, ResearchError> {
        self.dossiers.lock().await.push(dossier.clone());

        let mut answers = self.answers.lock().await;
        if answers.is_empty() {
            return Err(ResearchError::new("it was told nothing more to say"));
        }

        Ok(answers.remove(0))
    }
}

// a clock that shows the time it was set to
pub struct FixedClock {
    now: Mutex<OffsetDateTime>,
}

impl FixedClock {
    pub fn new(now: OffsetDateTime) -> Self {
        Self {
            now: Mutex::new(now),
        }
    }

    pub fn set(&self, now: OffsetDateTime) {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner) = now;
    }
}

impl Clock for FixedClock {
    fn now(&self) -> OffsetDateTime {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
