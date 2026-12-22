use crate::buying::check::Check;
use crate::buying::criteria::Criteria;
use crate::buying::dossier::Dossier;
use crate::buying::fair_price::FairPrices;
use crate::buying::kind::Kind;
use crate::buying::offer::Currency;
use crate::buying::omission::Omission;
use crate::buying::prospects::Prospects;
use crate::buying::ranking::Ranking;
use crate::listing::Listing;
use crate::task::TaskId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("this purchase has no criteria yet: say first what decides it")]
pub struct Undecided;

// one thing being bought, by the task of the same id: what decides it. Everything else follows from that and from what is
// known of the offers, and is worked out anew each time it is asked for
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Purchase {
    task: TaskId,
    criteria: Option<Criteria>,
    // what a sceptical reader of the criteria found their person's words to ask for beside them
    omissions: Vec<Omission>,
    version: u32,
}

impl Purchase {
    pub fn new(task: TaskId) -> Self {
        Self {
            task,
            criteria: None,
            omissions: Vec::new(),
            version: 1,
        }
    }

    pub fn restored(
        task: TaskId,
        criteria: Option<Criteria>,
        omissions: Vec<Omission>,
        version: u32,
    ) -> Self {
        Self {
            task,
            criteria,
            omissions,
            version,
        }
    }

    pub fn decided_by(self, criteria: Criteria, omissions: Vec<Omission>) -> Self {
        Self {
            criteria: Some(criteria),
            omissions,
            version: self.version + 1,
            ..self
        }
    }

    // all that is known of each offer, its fair price included once there are criteria to read prices by
    pub fn dossiers(&self, listings: &[Listing], kinds: &[Kind], checks: &[Check]) -> Vec<Dossier> {
        let priced_in = |listing: &Listing| match (&self.criteria, listing.offer().price()) {
            (Some(criteria), _) => criteria.currency().clone(),
            (None, Some(price)) => price.currency().clone(),
            (None, None) => Currency::new(""),
        };
        let dossiers = listings
            .iter()
            .map(|listing| {
                let check = checks.iter().find(|check| check.is_of(listing));

                Dossier::new(listing, kinds, check, &priced_in(listing))
            })
            .collect::<Vec<_>>();

        let Some(criteria) = &self.criteria else {
            return dossiers;
        };
        let fair_prices = FairPrices::new(&dossiers, criteria);

        dossiers
            .into_iter()
            .map(|dossier| {
                let fair = fair_prices.of_listing(dossier.listing());

                dossier.priced(fair, criteria)
            })
            .collect()
    }

    pub fn ranking(&self, dossiers: &[Dossier]) -> Result<Ranking, Undecided> {
        let criteria = self.criteria.as_ref().ok_or(Undecided)?;

        Ok(Ranking::new(dossiers, criteria))
    }

    pub fn prospects(
        &self,
        ranking: &Ranking,
        dossiers: &[Dossier],
    ) -> Result<Prospects, Undecided> {
        let criteria = self.criteria.as_ref().ok_or(Undecided)?;

        Ok(Prospects::new(ranking, dossiers, criteria))
    }

    pub fn task(&self) -> TaskId {
        self.task
    }

    pub fn criteria(&self) -> Option<&Criteria> {
        self.criteria.as_ref()
    }

    // those the criteria neither weigh nor set aside
    pub fn omissions(&self) -> Vec<&Omission> {
        let settles = |omission: &Omission| {
            self.criteria.as_ref().is_some_and(|criteria| criteria.settles(omission))
        };

        self.omissions.iter().filter(|omission| !settles(omission)).collect()
    }

    pub fn version(&self) -> u32 {
        self.version
    }
}
