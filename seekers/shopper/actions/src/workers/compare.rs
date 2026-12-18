use seeker::port::Broker;
use shopper_domain::candidate::Mark;
use shopper_domain::errand::{Errand, Stage};
use shopper_domain::fact::Fact;
use shopper_domain::step::Trouble;

use crate::findings::Findings;
use crate::models::{Case, Comparer, Thing};
use crate::workers::work::{broker_trouble, model_trouble};

// has the few worth it read closely, each against the others and by what is said of such things, for the picks
pub struct Compare<'a> {
    findings: Findings<'a>,
    comparer: &'a dyn Comparer,
}

impl<'a> Compare<'a> {
    pub fn new(broker: &'a dyn Broker, comparer: &'a dyn Comparer) -> Self {
        Self {
            findings: Findings::new(broker),
            comparer,
        }
    }

    pub async fn run(&self, errand: &Errand, revision: u32, round: u32) -> Result<Fact, Trouble> {
        let Stage::Comparing(comparing, shortlist) = errand.stage() else {
            return Err(Trouble::Lasting {
                reason: "its errand has nothing to compare".to_owned(),
            });
        };
        let kept = shortlist
            .kept()
            .iter()
            .filter_map(|number| errand.candidate(*number))
            .collect::<Vec<_>>();

        let mut texts = self.findings.texts(&kept).await.map_err(broker_trouble)?;
        let things = kept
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

        let case = Case::new(errand.goal(), things, turned_down)
            .with_reports(errand.reports())
            .with_news(comparing.news().to_vec());
        let picks = self.comparer.compare(&case).await.map_err(model_trouble)?;

        Ok(Fact::Compared {
            revision,
            round,
            picks,
        })
    }
}
