use crate::buying::criteria::{Concern, Criteria, Score};
use crate::buying::dossier::Dossier;
use crate::buying::offer::Money;
use crate::buying::prospects::{Contender, Prospects, Support};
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
    // each a line of its own
    pub speaks_for: Vec<String>,
    pub speaks_against: Vec<String>,
    // what to ask its seller before paying
    pub to_ask: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdviceDraft {
    pub words: String,
    // none when nothing is good enough
    pub lead: Option<AdvisedDraft>,
    pub runner_up: Option<AdvisedDraft>,
    // the one that comes nearest, when nothing is good enough
    pub nearest: Option<AdvisedDraft>,
    // the one that would lead, were its seller to say well of what its ad leaves out
    pub ask_first: Option<AdvisedDraft>,
}

// an offer as it was advised: the agent's words, and the shopper's own figures as they stood then
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Advised {
    name: String,
    speaks_for: Vec<String>,
    speaks_against: Vec<String>,
    to_ask: Vec<String>,
    price: Option<Money>,
    fair_price: Option<Money>,
    loss_a_year: Option<Money>,
    cost_a_year: Option<Money>,
    score: Score,
    place: Place,
    // what its seller has to say well of first: without it, it isn't good enough, or doesn't lead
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
        let lines = |lines: &[String]| {
            let lines = lines.iter().map(|line| line.trim().to_owned());

            lines.filter(|line| !line.is_empty()).collect()
        };

        Self {
            name: draft.name.trim().to_owned(),
            speaks_for: lines(&draft.speaks_for),
            speaks_against: lines(&draft.speaks_against),
            to_ask: lines(&draft.to_ask),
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
        speaks_for: Vec<String>,
        speaks_against: Vec<String>,
        to_ask: Vec<String>,
        price: Option<Money>,
        fair_price: Option<Money>,
        loss_a_year: Option<Money>,
        cost_a_year: Option<Money>,
        place: Place,
        only_if: Vec<Variable>,
    ) -> Self {
        Self {
            name: name.to_owned(),
            speaks_for,
            speaks_against,
            to_ask,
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

    pub fn speaks_for(&self) -> &[String] {
        &self.speaks_for
    }

    pub fn speaks_against(&self) -> &[String] {
        &self.speaks_against
    }

    pub fn to_ask(&self) -> &[String] {
        &self.to_ask
    }

    // what is to be found out of it before paying, by whoever found it open: the ranking, its limits, its reader
    fn open(&self) -> Vec<String> {
        let only_if = self.only_if.iter().map(ToString::to_string);
        let unsaid = self.place.unsaid().iter().filter(|limit| limit.is_asked_for());
        let unsaid = unsaid.map(ToString::to_string);

        only_if.chain(unsaid).chain(self.place.doubts().iter().cloned()).collect()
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

    // what it comes to once its seller has said well of what it hangs on
    pub fn at_best(&self) -> Score {
        self.place.answered_well(&self.only_if).score()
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
        "#{} leads with {}, short of the bar of {} only by what its seller can say: {asked}. Advise it as the lead, with \
         that first in to_ask",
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
    #[error(
        "#{} would lead with {}, were its seller to say well of {asked}: name it as ask_first, with that first in \
         to_ask, and no runner-up beside it",
        .listing.value(), .at_best.value()
    )]
    AskUnnamed {
        listing: ListingNumber,
        at_best: Score,
        asked: String,
    },
    #[error("no offer would lead by what its seller can still say: name none as ask_first")]
    NoneToAsk,
    #[error(
        "#{} has things to find out before paying, and to_ask is empty: {open}. Say in to_ask what to ask its seller",
        .listing.value()
    )]
    Unasked {
        listing: ListingNumber,
        open: String,
    },
}

// what a purchase comes to: one offer to take, or nothing yet, and at most one beside it: the one that would beat it, were
// its seller to say well of what its ad leaves out, or the next in the ranking. Which they are follows from the ranking; the
// agent has them right, or is told where it differs
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Advice {
    words: String,
    verdict: Verdict,
    ask_first: Option<Box<Advised>>,
    // the facts of its kind that alone carry the lead
    rests_on: Vec<Support>,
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
        // one nobody has read whole yet holds an advice up only while there is time to read it
        let to_ask = prospects.asks().iter().find_map(|ask| {
            let place = ranking.place(ask.listing())?;

            (place.is_checked() || !is_due).then_some((ask, place))
        });
        let mut named = ranked.iter().copied().chain(to_ask.map(|(_, place)| place));
        if let Some(place) = named.find(|place| !place.is_checked()) {
            return Err(AdviceError::Unchecked(place.listing()));
        }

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

                let advised = Advised::new(draft, place, dossier, criteria, only_if);
                let open = advised.open();
                if advised.to_ask.is_empty() && !open.is_empty() {
                    return Err(AdviceError::Unasked {
                        listing: place.listing(),
                        open: open.join("; "),
                    });
                }

                Ok(advised)
            };

        let ask_first = match (to_ask, &draft.ask_first) {
            (Some((ask, place)), Some(named)) if draft.runner_up.is_none() => {
                let only_if = ask.unsaid().to_vec();

                Some(Box::new(advised(
                    named,
                    place,
                    only_if,
                    "to ask about first",
                )?))
            }
            (Some((ask, _)), Some(_) | None) => {
                let asked = ask.unsaid().iter().map(ToString::to_string).collect::<Vec<_>>();

                return Err(AdviceError::AskUnnamed {
                    listing: ask.listing(),
                    at_best: ask.at_best(),
                    asked: asked.join(", "),
                });
            }
            (None, Some(_)) => return Err(AdviceError::NoneToAsk),
            (None, None) => None,
        };

        let clearing = ranked.iter().map_while(|place| {
            let only_if = place.short_of(bar, prospects.sellers_say())?;

            Some((*place, only_if))
        });
        let clearing = clearing.collect::<Vec<_>>();
        let verdict = match (clearing.as_slice(), ranked.first(), &draft.lead) {
            ([(lead, only_if), others @ ..], _, Some(named)) => {
                let lead = advised(named, lead, only_if.clone(), "in the lead")?;
                let runner_up = others.first().filter(|_| ask_first.is_none());
                let runner_up = match (runner_up, &draft.runner_up) {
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

        let rests_on = match &verdict {
            Verdict::Take { .. } => prospects.supports().to_vec(),
            Verdict::NothingYet { .. } => Vec::new(),
        };
        let kept_out = ranking
            .reasons()
            .into_iter()
            .map(|(reason, count)| (reason.words().to_owned(), count))
            .collect();

        Ok(Self {
            words: draft.words.trim().to_owned(),
            verdict,
            ask_first,
            rests_on,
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
        ask_first: Option<Box<Advised>>,
        rests_on: Vec<Support>,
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
            ask_first,
            rests_on,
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
        let ranked = match &self.verdict {
            Verdict::Take { lead, runner_up } => [Some(lead), runner_up.as_deref()],
            Verdict::NothingYet { nearest } => [nearest.as_ref(), None],
        };

        ranked.into_iter().flatten().chain(self.ask_first.as_deref()).collect()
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

    pub fn ask_first(&self) -> Option<&Advised> {
        self.ask_first.as_deref()
    }

    pub fn rests_on(&self) -> &[Support] {
        &self.rests_on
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

    // a sofa by what its seller says of it, and whether it was read whole
    struct Sofa {
        number: u32,
        said: Vec<(&'static str, f64)>,
        is_read: bool,
    }

    fn told(purchase: &Purchase, sofas: &[Sofa]) -> Vec<Dossier> {
        let shop = CounterpartyId::new("big-shop");
        let mut checks = Vec::new();
        let mut listings = Vec::new();

        for sofa in sofas {
            let place = FindingPlace::new(OrderId::new(Uuid::from_u128(1)), sofa.number.into());
            let said = sofa.said.iter();
            let said = said.map(|(name, figure)| (Variable::new(name), Value::number(*figure)));
            let listing = Listing::new(
                purchase.task(),
                ListingNumber::new(sofa.number),
                ItemId::found(&shop, None, place),
                shop.clone(),
                place,
                "Big sofa",
                None,
            )
            .with_offer(Offer::new(None, said.collect::<BTreeMap<_, _>>()));

            if sofa.is_read {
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

        purchase.dossiers(&listings, &[], &checks, &[])
    }

    // sofas by how soft they are alone, from 0 to 100
    fn ranked(purchase: &Purchase, sofas: &[(u32, f64, bool)]) -> (Vec<Dossier>, Ranking) {
        let sofas = sofas.iter().map(|(number, softness, is_read)| Sofa {
            number: *number,
            said: vec![("softness", *softness)],
            is_read: *is_read,
        });
        let dossiers = told(purchase, &sofas.collect::<Vec<_>>());
        let ranking = purchase.ranking(&dossiers).unwrap();

        (dossiers, ranking)
    }

    fn wish(name: &str, weight: u32) -> Wish {
        let scale = Scale::Even {
            nothing: Number::new(0.0),
            full: Number::new(100.0),
        };

        Wish::new(
            Concern::Fit,
            Variable::new(name),
            weight,
            scale,
            "to nap on",
        )
    }

    fn sofas_by(wishes: Vec<Wish>) -> Purchase {
        let criteria = Criteria::new(
            Currency::new("AED"),
            Vec::new(),
            wishes,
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
            speaks_for: vec!["It is soft".to_owned()],
            speaks_against: Vec::new(),
            to_ask: vec!["What it is stuffed with".to_owned()],
        })
    }

    #[test]
    fn advice_names_the_offers_the_ranking_leads_with_or_is_told_where_it_differs() {
        let purchase = sofas_by(vec![wish("softness", 10)]);
        let advise = |sofas: &[(u32, f64, bool)], lead, runner_up, nearest| {
            let (dossiers, _) = ranked(&purchase, sofas);
            let draft = AdviceDraft {
                words: "Take it".to_owned(),
                lead,
                runner_up,
                nearest,
                ask_first: None,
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
    fn an_offer_its_seller_could_put_in_the_lead_goes_out_in_the_runner_ups_place() {
        let purchase = sofas_by(vec![wish("softness", 80), wish("clean", 20)]);
        let sofas = |is_silent_one_read| {
            let sofa = |number, said, is_read| Sofa {
                number,
                said,
                is_read,
            };

            told(
                &purchase,
                &[
                    sofa(1, vec![("softness", 80.0), ("clean", 100.0)], true),
                    sofa(2, vec![("softness", 75.0), ("clean", 100.0)], true),
                    sofa(3, vec![("softness", 90.0)], is_silent_one_read),
                ],
            )
        };
        let advise = |dossiers: &[Dossier], runner_up, ask_first, is_due| {
            let draft = AdviceDraft {
                words: "Take it".to_owned(),
                lead: named(1),
                runner_up,
                nearest: None,
                ask_first,
            };
            let advice = Advice::new(&draft, &purchase, dossiers, &Coverage::default(), is_due)?;
            let offers = advice.offers().into_iter().map(|offer| {
                let only_if = offer.only_if().iter().map(ToString::to_string).collect::<Vec<_>>();

                (
                    offer.listing().value(),
                    offer.at_best().value(),
                    only_if.join(", "),
                )
            });

            Ok(offers.collect::<Vec<_>>())
        };

        let lead = (1, 84, String::new());
        let ask = (3, 92, "clean".to_owned());
        assert_eq!(
            advise(&sofas(true), None, named(3), false),
            Ok(vec![lead.clone(), ask])
        );
        assert_eq!(
            advise(&sofas(true), named(2), None, false),
            Err(AdviceError::AskUnnamed {
                listing: ListingNumber::new(3),
                at_best: Score::new(92),
                asked: "clean".to_owned(),
            })
        );

        let unread = Err(AdviceError::Unchecked(ListingNumber::new(3)));
        assert_eq!(advise(&sofas(false), None, named(3), false), unread);
        assert_eq!(
            advise(&sofas(false), named(2), None, true),
            Ok(vec![lead, (2, 80, String::new())])
        );
    }

    #[test]
    fn advice_is_beaten_only_by_an_offer_past_the_bar_that_leads_over_the_one_it_named() {
        let purchase = sofas_by(vec![wish("softness", 10)]);
        let (dossiers, _) = ranked(&purchase, &[(1, 80.0, true)]);
        let draft = AdviceDraft {
            words: "Take it".to_owned(),
            lead: named(1),
            runner_up: None,
            nearest: None,
            ask_first: None,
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
