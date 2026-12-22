use crate::buying::criteria::{Concern, Criteria, Score, Wish};
use crate::buying::dossier::{Dossier, Known, Origin};
use crate::buying::offer::Money;
use crate::buying::prospects::{Contender, Prospects};
use crate::buying::purchase::{Purchase, Undecided};
use crate::buying::ranking::{Place, Ranking};
use crate::buying::value::{Value, Variable};
use crate::coverage::Coverage;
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
    // what its seller has to say well of first: without it, it isn't good enough
    only_if: Vec<Variable>,
}

impl Advised {
    pub fn new(
        draft: &AdvisedDraft,
        place: &Place,
        dossier: &Dossier,
        criteria: &Criteria,
        only_if: Vec<Variable>,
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
            only_if,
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
        only_if: Vec<Variable>,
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
            only_if,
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

    pub fn only_if(&self) -> &[Variable] {
        &self.only_if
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
    #[error(transparent)]
    Undecided(#[from] Undecided),
    #[error(
        "their words ask for more than the criteria weigh: {0}. Weigh each, or set it aside and say why: they are told"
    )]
    LeftOut(String),
    #[error(
        "{0}, which the criteria weigh, is said of no offer: look it up for the kinds in front, or set it aside and say \
         why: they are told"
    )]
    Unheard(String),
    #[error(
        "the lead may not be the best: {0}. Look these up and keep them with note_kind, as not_found where nobody says, \
         and rank again"
    )]
    MayLead(String),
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
        "#{} leads with {}, short of the bar of {} only by what its seller can say: {asked}. Advise it as the lead, and say \
         first in speaks_against what to ask them",
        .lead.value(), .score.value(), .bar.value()
    )]
    ClearsOnceSaid {
        lead: ListingNumber,
        score: Score,
        bar: Score,
        asked: String,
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
    // how much of the decision each concern was, of 100
    judged_by: Vec<(Concern, u32)>,
    // how many offers it was chosen from, and how many of them each limit keeps out
    seen: usize,
    kept_out: Vec<(String, usize)>,
    // the sources that may have more
    unfinished: Vec<String>,
    // what it doesn't take into account, and why
    left_open: Vec<String>,
}

impl Advice {
    // an advice is held up by no more of the kinds that may lead yet than are told at once
    const MOST_TOLD: usize = 8;

    pub fn new(
        draft: &AdviceDraft,
        purchase: &Purchase,
        dossiers: &[Dossier],
        coverage: &Coverage,
        // whether there is no time left to settle what is open: then it is told with the advice
        is_due: bool,
    ) -> Result<Self, AdviceError> {
        let criteria = purchase.criteria().ok_or(Undecided)?;
        let ranking = purchase.ranking(dossiers)?;
        let prospects = purchase.prospects(&ranking, dossiers)?;
        let left_open = Self::find_open(purchase, criteria, &prospects, is_due)?;

        let bar = criteria.bar();
        let ranked = ranking.places().iter().take(2).collect::<Vec<_>>();
        if let Some(place) = ranked.iter().find(|place| !place.is_checked()) {
            return Err(AdviceError::Unchecked(place.listing()));
        }

        // a wish some offer answers for itself and nobody says of a whole kind
        let sellers_say = criteria.wishes().iter().map(Wish::variable).filter(|variable| {
            let origins = dossiers
                .iter()
                .filter_map(|dossier| dossier.known().get(*variable).map(Known::origin));
            let is_of_kinds = dossiers.iter().any(|dossier| dossier.is_unfound(variable))
                || origins.clone().any(|origin| matches!(origin, Origin::Kind { .. }));
            let is_of_offers = origins
                .clone()
                .any(|origin| matches!(origin, Origin::Offer | Origin::Check { .. }));

            is_of_offers && !is_of_kinds
        });
        let sellers_say = sellers_say.cloned().collect::<Vec<_>>();

        let advised =
            |draft: &AdvisedDraft, place: &Place, only_if: Vec<Variable>, role: &'static str| {
                if draft.listing != place.listing() {
                    return Err(AdviceError::Another {
                        role,
                        given: draft.listing,
                        ranked: place.listing(),
                    });
                }
                let dossier = dossiers.iter().find(|dossier| dossier.listing() == place.listing());
                let dossier = dossier.ok_or(AdviceError::Unchecked(place.listing()))?;

                Ok(Advised::new(draft, place, dossier, criteria, only_if))
            };

        let clearing = ranked.iter().map_while(|place| {
            let only_if = place.short_of(bar, &sellers_say)?;

            Some((*place, only_if))
        });
        let clearing = clearing.collect::<Vec<_>>();
        let verdict = match (clearing.as_slice(), ranked.first(), &draft.lead) {
            ([(lead, only_if), others @ ..], _, Some(named)) => {
                let lead = advised(named, lead, only_if.clone(), "in the lead")?;
                let runner_up = match (others.first(), &draft.runner_up) {
                    (Some((place, only_if)), Some(named)) => {
                        Some(Box::new(advised(named, place, only_if.clone(), "next")?))
                    }
                    (Some((place, _)), None) => {
                        return Err(AdviceError::RunnerUpUnnamed(place.listing()));
                    }
                    (None, Some(_)) => return Err(AdviceError::NoRunnerUp),
                    (None, None) => None,
                };

                Verdict::Take { lead, runner_up }
            }
            ([(lead, only_if), ..], _, None) if !only_if.is_empty() => {
                let asked = only_if.iter().map(ToString::to_string).collect::<Vec<_>>();

                return Err(AdviceError::ClearsOnceSaid {
                    lead: lead.listing(),
                    score: lead.score(),
                    bar,
                    asked: asked.join(", "),
                });
            }
            ([(lead, _), ..], _, None) => {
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
                    nearest: Some(advised(named, place, Vec::new(), "nearest")?),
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
            judged_by: criteria.shares(),
            seen: ranking.places().len() + ranking.excluded().len(),
            kept_out,
            unfinished: coverage.unfinished(),
            left_open,
        })
    }

    // what is open and may be told with an advice, or the first thing that holds it up
    fn find_open(
        purchase: &Purchase,
        criteria: &Criteria,
        prospects: &Prospects,
        is_due: bool,
    ) -> Result<Vec<String>, AdviceError> {
        let omissions = purchase.open_omissions().into_iter().map(|omission| {
            format!(
                "\"{}\" asks for {}: {}",
                omission.words(),
                omission.variable(),
                omission.why()
            )
        });
        let omissions = omissions.collect::<Vec<_>>();
        if !omissions.is_empty() && !is_due {
            return Err(AdviceError::LeftOut(omissions.join("; ")));
        }

        let unheard = prospects.unheard().iter().map(ToString::to_string).collect::<Vec<_>>();
        if !unheard.is_empty() && !is_due {
            return Err(AdviceError::Unheard(unheard.join(", ")));
        }

        let contenders = prospects.contenders().iter().take(Self::MOST_TOLD);
        let contenders = contenders.map(Contender::words).collect::<Vec<_>>();
        if !contenders.is_empty() && !is_due {
            return Err(AdviceError::MayLead(contenders.join("; ")));
        }

        let set_aside = criteria.set_aside().iter();
        let set_aside = set_aside.map(|aside| format!("{}: {}", aside.variable(), aside.why()));
        let unheard = unheard.iter().map(|variable| format!("nobody says {variable} of any"));

        Ok(set_aside.chain(omissions).chain(unheard).chain(contenders).collect())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn restored(
        words: &str,
        verdict: Verdict,
        bar: Score,
        judged_by: Vec<(Concern, u32)>,
        seen: usize,
        kept_out: Vec<(String, usize)>,
        unfinished: Vec<String>,
        left_open: Vec<String>,
    ) -> Self {
        Self {
            words: words.to_owned(),
            verdict,
            bar,
            judged_by,
            seen,
            kept_out,
            unfinished,
            left_open,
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

    pub fn judged_by(&self) -> &[(Concern, u32)] {
        &self.judged_by
    }

    pub fn seen(&self) -> usize {
        self.seen
    }

    pub fn kept_out(&self) -> &[(String, usize)] {
        &self.kept_out
    }

    pub fn unfinished(&self) -> &[String] {
        &self.unfinished
    }

    pub fn left_open(&self) -> &[String] {
        &self.left_open
    }

    pub fn offer(&self, listing: ListingNumber) -> Option<&Advised> {
        self.offers().into_iter().find(|offer| offer.listing() == listing)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;
    use crate::buying::check::{Check, Checked};
    use crate::buying::criteria::{Comparison, Concern, Scale, Wish};
    use crate::buying::offer::{Currency, Offer};
    use crate::buying::purchase::Purchase;
    use crate::buying::value::Number;
    use crate::listing::{FindingPlace, ItemId, Listing};
    use crate::search::{CounterpartyId, OrderId};
    use crate::task::TaskId;

    // sofas by how soft they are, from 0 to 100, those read whole marked so
    fn ranked(purchase: &Purchase, sofas: &[(u32, f64, bool)]) -> (Vec<Dossier>, Ranking) {
        let shop = CounterpartyId::new("big-shop");
        let mut checks = Vec::new();
        let mut listings = Vec::new();

        for (number, softness, is_checked) in sofas {
            let place = FindingPlace::new(OrderId::new(Uuid::from_u128(1)), u64::from(*number));
            let softness = (Variable::new("softness"), Value::number(*softness));
            let listing = Listing::new(
                purchase.task(),
                ListingNumber::new(*number),
                ItemId::found(&shop, None, place),
                shop.clone(),
                place,
                "Big sofa",
                None,
            )
            .with_offer(Offer::new(None, BTreeMap::from([softness])));

            if *is_checked {
                checks.push(Check::new(
                    purchase.task(),
                    listing.number(),
                    place,
                    Checked::new(Vec::new(), Vec::new()),
                    datetime!(2026-01-01 10:00 UTC),
                ));
            }
            listings.push(listing);
        }

        let dossiers = purchase.dossiers(&listings, &[], &checks);
        let ranking = purchase.ranking(&dossiers).unwrap();

        (dossiers, ranking)
    }

    fn sofas_by_softness() -> Purchase {
        let scale = Scale::Even {
            nothing: Number::new(0.0),
            full: Number::new(100.0),
        };
        let criteria = Criteria::new(
            Currency::new("AED"),
            Vec::new(),
            vec![Wish::new(
                Concern::Fit,
                Variable::new("softness"),
                10,
                scale,
                "to nap on",
            )],
            Comparison::default(),
            Vec::new(),
            Number::new(1.0),
            Score::new(70),
        );

        Purchase::new(TaskId::new(Uuid::from_u128(2))).decided_by(criteria.unwrap())
    }

    fn named(listing: u32) -> Option<AdvisedDraft> {
        Some(AdvisedDraft {
            listing: ListingNumber::new(listing),
            name: "Big sofa".to_owned(),
            speaks_for: "It is soft".to_owned(),
            speaks_against: None,
        })
    }

    #[test]
    fn advice_names_the_offers_the_ranking_leads_with_or_is_told_where_it_differs() {
        let purchase = sofas_by_softness();
        let advise = |sofas: &[(u32, f64, bool)], lead, runner_up, nearest| {
            let (dossiers, _) = ranked(&purchase, sofas);
            let draft = AdviceDraft {
                words: "Take it".to_owned(),
                lead,
                runner_up,
                nearest,
            };
            let advice = Advice::new(&draft, &purchase, &dossiers, &Coverage::default(), false);

            advice.map(|advice| {
                advice.offers().iter().map(|offer| offer.listing().value()).collect::<Vec<_>>()
            })
        };
        let soft = [(1, 80.0, true), (2, 90.0, true), (3, 75.0, false)];
        let hard = [(1, 40.0, true), (2, 60.0, true)];

        assert_eq!(advise(&soft, named(2), named(1), None), Ok(vec![2, 1]));
        assert_eq!(advise(&hard, None, None, named(2)), Ok(vec![2]));
        assert_eq!(advise(&[], None, None, None), Ok(vec![]));

        assert_eq!(
            advise(&soft, named(1), named(2), None),
            Err(AdviceError::Another {
                role: "in the lead",
                given: ListingNumber::new(1),
                ranked: ListingNumber::new(2),
            })
        );
        assert_eq!(
            advise(&hard, named(2), None, None),
            Err(AdviceError::BelowBar {
                nearest: ListingNumber::new(2),
                score: Score::new(60),
                bar: Score::new(70),
            })
        );
        assert_eq!(
            advise(&[(3, 75.0, false)], named(3), None, None),
            Err(AdviceError::Unchecked(ListingNumber::new(3)))
        );
    }

    #[test]
    fn advice_is_beaten_only_by_an_offer_past_the_bar_that_leads_over_the_one_it_named() {
        let purchase = sofas_by_softness();
        let (dossiers, _) = ranked(&purchase, &[(1, 80.0, true)]);
        let draft = AdviceDraft {
            words: "Take it".to_owned(),
            lead: named(1),
            runner_up: None,
            nearest: None,
        };
        let advice =
            Advice::new(&draft, &purchase, &dossiers, &Coverage::default(), false).unwrap();

        let beaten = [
            vec![(1, 80.0, true)],
            vec![(1, 80.0, true), (2, 75.0, false)],
            vec![(1, 80.0, true), (2, 95.0, false)],
            vec![(2, 60.0, false)],
        ]
        .map(|sofas| advice.is_beaten(&ranked(&purchase, &sofas).1));

        assert_eq!(beaten, [false, false, true, false]);
    }
}
