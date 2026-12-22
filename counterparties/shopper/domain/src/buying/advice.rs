use crate::buying::criteria::{Criteria, Score};
use crate::buying::dossier::Dossier;
use crate::buying::offer::Money;
use crate::buying::ranking::{Place, Ranking};
use crate::buying::value::{Value, Variable};
use crate::listing::ListingNumber;

// what the agent says of an offer it advises, and which one it takes it to be
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdvisedDraft {
    pub listing: ListingNumber,
    pub name: String,
    pub speaks_for: String,
    pub speaks_against: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdviceDraft {
    pub words: String,
    // none when nothing is good enough
    pub lead: Option<AdvisedDraft>,
    pub runner_up: Option<AdvisedDraft>,
    // the one that comes nearest, when nothing is good enough
    pub nearest: Option<AdvisedDraft>,
}

// an offer as it was advised: the agent's words, and the shopper's own figures as they stood then
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Advised {
    name: String,
    speaks_for: String,
    speaks_against: Option<String>,
    price: Option<Money>,
    fair_price: Option<Money>,
    loss_a_year: Option<Money>,
    cost_a_year: Option<Money>,
    score: Score,
    place: Place,
}

impl Advised {
    pub fn new(
        draft: &AdvisedDraft,
        place: &Place,
        dossier: &Dossier,
        criteria: &Criteria,
    ) -> Self {
        let money = |variable: &str| {
            let amount = dossier.value(&Variable::new(variable)).and_then(Value::as_number)?;

            Some(Money::new(amount, criteria.currency().clone()))
        };

        Self {
            name: draft.name.trim().to_owned(),
            speaks_for: draft.speaks_for.trim().to_owned(),
            speaks_against: draft.speaks_against.as_deref().map(str::trim).map(str::to_owned),
            price: money(Variable::PRICE),
            fair_price: money(Variable::FAIR_PRICE),
            loss_a_year: money(Variable::LOSS_A_YEAR),
            cost_a_year: money(Variable::COST_A_YEAR),
            score: place.score(),
            place: place.clone(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn restored(
        name: &str,
        speaks_for: &str,
        speaks_against: Option<&str>,
        price: Option<Money>,
        fair_price: Option<Money>,
        loss_a_year: Option<Money>,
        cost_a_year: Option<Money>,
        place: Place,
    ) -> Self {
        Self {
            name: name.to_owned(),
            speaks_for: speaks_for.to_owned(),
            speaks_against: speaks_against.map(str::to_owned),
            price,
            fair_price,
            loss_a_year,
            cost_a_year,
            score: place.score(),
            place,
        }
    }

    pub fn listing(&self) -> ListingNumber {
        self.place.listing()
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn speaks_for(&self) -> &str {
        &self.speaks_for
    }

    pub fn speaks_against(&self) -> Option<&str> {
        self.speaks_against.as_deref()
    }

    pub fn price(&self) -> Option<&Money> {
        self.price.as_ref()
    }

    pub fn fair_price(&self) -> Option<&Money> {
        self.fair_price.as_ref()
    }

    pub fn loss_a_year(&self) -> Option<&Money> {
        self.loss_a_year.as_ref()
    }

    pub fn cost_a_year(&self) -> Option<&Money> {
        self.cost_a_year.as_ref()
    }

    pub fn score(&self) -> Score {
        self.score
    }

    pub fn place(&self) -> &Place {
        &self.place
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Take {
        lead: Advised,
        runner_up: Option<Box<Advised>>,
    },
    // nothing clears the bar, and what comes nearest to it
    NothingYet {
        nearest: Option<Advised>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AdviceError {
    #[error(
        "#{} hasn't been read whole against its ad since it was found: check the finalists first",
        .0.value()
    )]
    Unchecked(ListingNumber),
    #[error(
        "#{} is not the offer the ranking has {}: that is #{}. If the ranking is wrong, correct the fact or the criterion \
         it is wrong about, and it will rank anew",
        .given.value(), .role, .ranked.value()
    )]
    Another {
        role: &'static str,
        given: ListingNumber,
        ranked: ListingNumber,
    },
    #[error(
        "#{} leads with {} and clears the bar of {}: advise it as the lead, or change what it is judged by",
        .lead.value(), .score.value(), .bar.value()
    )]
    Clears {
        lead: ListingNumber,
        score: Score,
        bar: Score,
    },
    #[error(
        "nothing clears the bar of {}: #{} comes nearest with {}. Advise with no lead, and it as the nearest",
        .bar.value(), .nearest.value(), .score.value()
    )]
    BelowBar {
        nearest: ListingNumber,
        score: Score,
        bar: Score,
    },
    #[error(
        "no offer is within the limits: advise with no lead and no nearest, and say which limit keeps the most out"
    )]
    NothingWithinLimits,
    #[error("the ranking has a runner-up, #{}: name it as well", .0.value())]
    RunnerUpUnnamed(ListingNumber),
    #[error("the ranking has no runner-up that clears the bar: name none")]
    NoRunnerUp,
    #[error("the ranking has a nearest offer, #{}: name it as well", .0.value())]
    NearestUnnamed(ListingNumber),
}

// what a purchase comes to: one offer to take and at most one beside it, or nothing yet. Which they are follows from the
// ranking; the agent has them right, or is told where it differs
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Advice {
    words: String,
    verdict: Verdict,
    bar: Score,
    // how many offers it was chosen from, and how many of them each limit keeps out
    seen: usize,
    kept_out: Vec<(String, usize)>,
}

impl Advice {
    pub fn new(
        draft: &AdviceDraft,
        ranking: &Ranking,
        dossiers: &[Dossier],
        criteria: &Criteria,
    ) -> Result<Self, AdviceError> {
        let bar = criteria.bar();
        let ranked = ranking.places().iter().take(2).collect::<Vec<_>>();
        if let Some(place) = ranked.iter().find(|place| !place.is_checked()) {
            return Err(AdviceError::Unchecked(place.listing()));
        }

        let advised = |draft: &AdvisedDraft, place: &Place, role: &'static str| {
            if draft.listing != place.listing() {
                return Err(AdviceError::Another {
                    role,
                    given: draft.listing,
                    ranked: place.listing(),
                });
            }
            let dossier = dossiers.iter().find(|dossier| dossier.listing() == place.listing());
            let dossier = dossier.ok_or(AdviceError::Unchecked(place.listing()))?;

            Ok(Advised::new(draft, place, dossier, criteria))
        };

        let clearing = ranked.iter().filter(|place| place.score() >= bar).collect::<Vec<_>>();
        let verdict = match (clearing.as_slice(), ranked.first(), &draft.lead) {
            ([lead, others @ ..], _, Some(named)) => {
                let lead = advised(named, lead, "in the lead")?;
                let runner_up = match (others.first(), &draft.runner_up) {
                    (Some(place), Some(named)) => Some(Box::new(advised(named, place, "next")?)),
                    (Some(place), None) => {
                        return Err(AdviceError::RunnerUpUnnamed(place.listing()));
                    }
                    (None, Some(_)) => return Err(AdviceError::NoRunnerUp),
                    (None, None) => None,
                };

                Verdict::Take { lead, runner_up }
            }
            ([lead, ..], _, None) => {
                return Err(AdviceError::Clears {
                    lead: lead.listing(),
                    score: lead.score(),
                    bar,
                });
            }
            ([], Some(nearest), Some(_)) => {
                return Err(AdviceError::BelowBar {
                    nearest: nearest.listing(),
                    score: nearest.score(),
                    bar,
                });
            }
            ([], Some(place), None) => match &draft.nearest {
                Some(named) => Verdict::NothingYet {
                    nearest: Some(advised(named, place, "nearest")?),
                },
                None => return Err(AdviceError::NearestUnnamed(place.listing())),
            },
            ([], None, None) if draft.nearest.is_none() => Verdict::NothingYet { nearest: None },
            ([], None, _) => return Err(AdviceError::NothingWithinLimits),
        };

        let kept_out = ranking
            .reasons()
            .into_iter()
            .map(|(reason, count)| (reason.words().to_owned(), count))
            .collect();

        Ok(Self {
            words: draft.words.trim().to_owned(),
            verdict,
            bar,
            seen: ranking.places().len() + ranking.excluded().len(),
            kept_out,
        })
    }

    pub fn restored(
        words: &str,
        verdict: Verdict,
        bar: Score,
        seen: usize,
        kept_out: Vec<(String, usize)>,
    ) -> Self {
        Self {
            words: words.to_owned(),
            verdict,
            bar,
            seen,
            kept_out,
        }
    }

    // the offers it shows, the one to take first
    pub fn offers(&self) -> Vec<&Advised> {
        match &self.verdict {
            Verdict::Take { lead, runner_up } => {
                std::iter::once(lead).chain(runner_up.as_deref()).collect()
            }
            Verdict::NothingYet { nearest } => nearest.iter().collect(),
        }
    }

    // whether another ranking brings something to tell of: an offer past the bar that now leads and didn't before
    pub fn is_beaten(&self, ranking: &Ranking) -> bool {
        let Some(leading) = ranking.places().first() else {
            return false;
        };
        if leading.score() < self.bar {
            return false;
        }

        match &self.verdict {
            Verdict::Take { lead, .. } => {
                lead.listing() != leading.listing()
                    && ranking
                        .place(lead.listing())
                        .is_none_or(|place| place.score() < leading.score())
            }
            Verdict::NothingYet { .. } => true,
        }
    }

    pub fn words(&self) -> &str {
        &self.words
    }

    pub fn verdict(&self) -> &Verdict {
        &self.verdict
    }

    pub fn bar(&self) -> Score {
        self.bar
    }

    pub fn seen(&self) -> usize {
        self.seen
    }

    pub fn kept_out(&self) -> &[(String, usize)] {
        &self.kept_out
    }
}
