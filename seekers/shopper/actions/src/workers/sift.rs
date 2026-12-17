use seeker::port::Broker;
use shopper_domain::candidate::Mark;
use shopper_domain::errand::Errand;
use shopper_domain::fact::Fact;
use shopper_domain::step::Trouble;

use crate::findings::Findings;
use crate::models::{Case, Sifter, Thing};
use crate::workers::work::{broker_trouble, model_trouble};

// has everything found for an errand read at a glance, to tell the few worth a close look
pub struct Sift<'a> {
    findings: Findings<'a>,
    sifter: &'a dyn Sifter,
}

impl<'a> Sift<'a> {
    pub fn new(broker: &'a dyn Broker, sifter: &'a dyn Sifter) -> Self {
        Self {
            findings: Findings::new(broker),
            sifter,
        }
    }

    pub async fn run(&self, errand: &Errand, revision: u32) -> Result<Fact, Trouble> {
        let choices = errand.choices();
        let mut texts = self.findings.texts(&choices).await.map_err(broker_trouble)?;

        let things = choices
            .into_iter()
            .map(|candidate| {
                let text = texts.remove(&candidate.number()).unwrap_or_default();
                Thing::new(candidate, errand.wants_met(candidate), text)
            })
            .collect();
        let turned_down = errand
            .candidates()
            .iter()
            .filter(|candidate| candidate.mark() == Some(Mark::Disliked))
            .collect();

        let case = Case::new(errand.goal(), things, turned_down);
        let glances = self.sifter.sift(&case).await.map_err(model_trouble)?;

        Ok(Fact::Sifted { revision, glances })
    }
}
