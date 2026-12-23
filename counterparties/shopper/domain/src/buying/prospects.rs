use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::buying::criteria::{Criteria, Score, Wish, YearlyCost};
use crate::buying::dossier::{Dossier, Known, Origin};
use crate::buying::ranking::{Place, Ranking};
use crate::buying::value::{Number, Value, Variable};
use crate::listing::ListingNumber;

// an offer that may lead yet: it would, were what is unsaid of it said, and said well
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contender {
    kind: Option<String>,
    listing: ListingNumber,
    score: Score,
    at_best: Score,
    unsaid: Vec<Variable>,
}

impl Contender {
    pub fn words(&self) -> String {
        let unsaid = self.unsaid.iter().map(ToString::to_string).collect::<Vec<_>>();

        format!(
            "{} (#{}, {} now, up to {}): {} not looked up",
            self.kind.as_deref().unwrap_or("one of no kind told"),
            self.listing.value(),
            self.score.value(),
            self.at_best.value(),
            unsaid.join(", ")
        )
    }

    pub fn kind(&self) -> Option<&str> {
        self.kind.as_deref()
    }

    pub fn listing(&self) -> ListingNumber {
        self.listing
    }

    pub fn score(&self) -> Score {
        self.score
    }

    pub fn at_best(&self) -> Score {
        self.at_best
    }

    pub fn unsaid(&self) -> &[Variable] {
        &self.unsaid
    }
}

// a fact looked up of the leading kind that carries its lead: were it the same as of the other, the other would lead
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Support {
    variable: Variable,
    known: Known,
    other: ListingNumber,
    other_kind: String,
    of_other: Known,
}

impl Support {
    pub fn restored(
        variable: Variable,
        known: Known,
        other: ListingNumber,
        other_kind: &str,
        of_other: Known,
    ) -> Self {
        Self {
            variable,
            known,
            other,
            other_kind: other_kind.to_owned(),
            of_other,
        }
    }

    pub fn variable(&self) -> &Variable {
        &self.variable
    }

    pub fn known(&self) -> &Known {
        &self.known
    }

    pub fn other(&self) -> ListingNumber {
        self.other
    }

    pub fn other_kind(&self) -> &str {
        &self.other_kind
    }

    pub fn of_other(&self) -> &Known {
        &self.of_other
    }
}

// what is told of whole kinds, and the best that is told of any: what a kind nobody has looked up may come to
struct LookedUp {
    best: BTreeMap<Variable, Score>,
    least_costs: BTreeMap<Variable, f64>,
}

impl LookedUp {
    fn new(dossiers: &[Dossier], criteria: &Criteria) -> Self {
        let told = |variable: &Variable| {
            let known = dossiers.iter().filter_map(|dossier| dossier.known().get(variable));
            let known = known.collect::<Vec<_>>();
            let is_of_kinds =
                known.iter().any(|known| matches!(known.origin(), Origin::Kind { .. }));

            is_of_kinds.then_some(known)
        };

        let best = criteria.wishes().iter().filter_map(|wish| {
            let worths = told(wish.variable())?.into_iter();
            let best = worths.filter_map(|known| wish.scale().worth(known.value())).max()?;

            Some((wish.variable().clone(), best))
        });
        let least_costs = criteria.yearly_costs().iter().map(YearlyCost::variable);
        let least_costs = least_costs.filter_map(|cost| {
            let costs = told(cost)?.into_iter();
            let least = costs.filter_map(|known| known.value().as_number()).min()?;

            Some((cost.clone(), least.value()))
        });

        Self {
            best: best.collect(),
            least_costs: least_costs.collect(),
        }
    }

    // what a wish may be worth at best to an offer that doesn't say, and what is to be looked up to know it. None when
    // looking its kind up tells nothing
    fn at_best(
        &self,
        wish: &Wish,
        dossier: &Dossier,
        criteria: &Criteria,
    ) -> Option<(Score, Vec<Variable>)> {
        let variable = wish.variable();
        if variable.as_str() != Variable::COST_A_YEAR {
            let best = self.best.get(variable).filter(|_| !dossier.is_unfound(variable))?;

            return Some((*best, vec![variable.clone()]));
        }

        let mut cost = number(dossier, &Variable::new(Variable::LOSS_A_YEAR))?;
        let mut missing = Vec::new();
        for part in criteria.yearly_costs().iter().map(YearlyCost::variable) {
            cost += match number(dossier, part) {
                Some(known) => known,
                None => {
                    missing.push(part.clone());
                    self.least_costs.get(part).filter(|_| !dossier.is_unfound(part)).copied()?
                }
            };
        }

        Some((wish.scale().worth(&Value::number(cost))?, missing))
    }
}

// how far a ranking can be trusted: what looking things up or asking a seller may change in it, and what its lead rests on
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prospects {
    contenders: Vec<Contender>,
    asks: Vec<Contender>,
    // what is an offer's own, so that only its seller can say it
    sellers_say: Vec<Variable>,
    // what is weighed though nobody says it of any offer
    unheard: Vec<Variable>,
    supports: Vec<Support>,
}

impl Prospects {
    // what a person can ask a seller in one message
    const MOST_ASKED: usize = 3;

    pub fn new(ranking: &Ranking, dossiers: &[Dossier], criteria: &Criteria) -> Self {
        let Some(lead) = ranking.places().first() else {
            return Self::default();
        };
        let dossiers_by_listing =
            dossiers.iter().map(|dossier| (dossier.listing(), dossier)).collect::<BTreeMap<_, _>>();
        let looked_up = LookedUp::new(dossiers, criteria);

        let mut contenders = BTreeMap::<String, Contender>::new();
        for place in ranking.places() {
            let Some(dossier) = dossiers_by_listing.get(&place.listing()) else {
                continue;
            };
            let Some(kind) = kind(dossier) else {
                continue;
            };

            let mut worths = BTreeMap::new();
            let mut unsaid = Vec::new();
            let mut unread = BTreeMap::new();
            let unknown = place.parts().iter().filter(|part| part.worth().is_none());
            for variable in unknown.map(|part| part.variable()) {
                let wish = criteria.wishes().iter().find(|wish| wish.variable() == variable);
                let at_best = wish.and_then(|wish| looked_up.at_best(wish, dossier, criteria));
                match at_best {
                    Some((worth, missing)) => {
                        worths.insert(variable.clone(), Some(worth));
                        unsaid.extend(missing);
                    }
                    None if !place.is_checked() && !variable.is_worked_out() => {
                        unread.insert(variable.clone(), None);
                    }
                    None => {}
                }
            }

            let supposed = place.supposing(&worths);
            if unsaid.is_empty() || supposed.points() <= lead.supposing(&unread).points() {
                continue;
            }
            let contender = Contender {
                kind: Some(kind.clone()),
                listing: place.listing(),
                score: place.score(),
                at_best: supposed.score(),
                unsaid,
            };
            let is_better =
                contenders.get(&kind).is_none_or(|best| best.at_best < contender.at_best);
            if is_better {
                contenders.insert(kind, contender);
            }
        }
        let mut contenders = contenders.into_values().collect::<Vec<_>>();
        contenders.sort_by_key(|contender| Reverse((contender.at_best, contender.score)));

        let costs = criteria.yearly_costs().iter().map(YearlyCost::variable);
        let weighed = criteria.wishes().iter().map(Wish::variable).chain(costs);
        let unheard = weighed.filter(|variable| {
            !variable.is_worked_out()
                && dossiers.iter().all(|dossier| dossier.value(variable).is_none())
        });

        let sellers_say = Self::said_by_sellers(dossiers, criteria);

        Self {
            contenders,
            asks: Self::asks_of(
                lead,
                ranking.places(),
                &dossiers_by_listing,
                criteria.bar(),
                &sellers_say,
            ),
            sellers_say,
            unheard: unheard.cloned().collect(),
            supports: Self::supports_of(lead, ranking, &dossiers_by_listing, criteria),
        }
    }

    // the wishes some offer answers for itself and nobody looks up of a whole kind
    fn said_by_sellers(dossiers: &[Dossier], criteria: &Criteria) -> Vec<Variable> {
        let wished = criteria.wishes().iter().map(Wish::variable);
        let said = wished.filter(|variable| {
            let known = dossiers.iter().filter_map(|dossier| dossier.known().get(*variable));
            let origins = known.map(Known::origin).collect::<Vec<_>>();
            let is_of_kinds = dossiers.iter().any(|dossier| dossier.is_unfound(variable))
                || origins.iter().any(|origin| matches!(origin, Origin::Kind { .. }));

            !is_of_kinds
                && origins.iter().any(|origin| {
                    matches!(
                        origin,
                        Origin::Offer | Origin::Check { .. } | Origin::Seller { .. }
                    )
                })
        });

        said.cloned().collect()
    }

    // what is unsaid of the lead as well tells nothing of which of the two is better, so it is not asked about. They stay in
    // the order of the ranking: the one that may go furthest is the one that says least, which is no reason to trust it
    fn asks_of(
        lead: &Place,
        places: &[Place],
        dossiers: &BTreeMap<ListingNumber, &Dossier>,
        bar: Score,
        sellers_say: &[Variable],
    ) -> Vec<Contender> {
        let open_of_lead = lead.open_to(sellers_say);
        let known_of_lead = sellers_say.iter().filter(|variable| !open_of_lead.contains(variable));
        let known_of_lead = known_of_lead.cloned().collect::<Vec<_>>();

        let asks = places.iter().skip(1).filter_map(|place| {
            let mut unsaid = place.open_to(&known_of_lead);
            unsaid.truncate(Self::MOST_ASKED);
            let at_best = place.answered_well(&unsaid).score();
            let would_lead = !unsaid.is_empty() && at_best > lead.score() && at_best >= bar;

            would_lead.then(|| Contender {
                kind: dossiers.get(&place.listing()).and_then(|dossier| kind(dossier)),
                listing: place.listing(),
                score: place.score(),
                at_best,
                unsaid,
            })
        });

        asks.collect()
    }

    fn supports_of(
        lead: &Place,
        ranking: &Ranking,
        dossiers: &BTreeMap<ListingNumber, &Dossier>,
        criteria: &Criteria,
    ) -> Vec<Support> {
        let Some(leading) = dossiers.get(&lead.listing()) else {
            return Vec::new();
        };
        let leading_kind = kind(leading);
        let other = ranking.places().iter().find_map(|place| {
            let dossier = dossiers.get(&place.listing())?;
            let other_kind = kind(dossier)?;

            (Some(&other_kind) != leading_kind.as_ref()).then_some((place, dossier, other_kind))
        });
        let Some((place, other, other_kind)) = other else {
            return Vec::new();
        };

        let mut supports = Vec::new();
        for variable in criteria.variables() {
            let known = leading.known().get(variable);
            let of_other = other.known().get(variable);
            let (Some(known), Some(of_other)) = (known, of_other) else {
                continue;
            };
            if !matches!(known.origin(), Origin::Kind { .. }) {
                continue;
            }

            let mut worths = BTreeMap::new();
            for wish in criteria.wishes() {
                let supposed = if wish.variable() == variable {
                    Some(of_other.value().clone())
                } else if wish.variable().as_str() == Variable::COST_A_YEAR
                    && criteria.yearly_costs().iter().any(|cost| cost.variable() == variable)
                {
                    let cost = number(leading, wish.variable());
                    let own = known.value().as_number().map(Number::value);
                    let theirs = of_other.value().as_number().map(Number::value);

                    cost.zip(own)
                        .zip(theirs)
                        .map(|((cost, own), theirs)| Value::number(cost - own + theirs))
                } else {
                    None
                };

                if let Some(worth) = supposed.and_then(|value| wish.scale().worth(&value)) {
                    worths.insert(wish.variable().clone(), Some(worth));
                }
            }

            if lead.supposing(&worths).points() < place.points() {
                supports.push(Support {
                    variable: variable.clone(),
                    known: known.clone(),
                    other: place.listing(),
                    other_kind: other_kind.clone(),
                    of_other: of_other.clone(),
                });
            }
        }

        supports
    }

    // the best offer of each kind that would lead, were what nobody has looked up of it as good as the best of the others,
    // the one that may go furthest first; the leading kind too, while something of it is open. What an ad may still say,
    // unread, is held against neither it nor the lead
    pub fn contenders(&self) -> &[Contender] {
        &self.contenders
    }

    // the offers that would lead and clear the bar, were their sellers to say well of what their ads leave out, the nearest
    // to the lead as it stands first
    pub fn asks(&self) -> &[Contender] {
        &self.asks
    }

    pub fn sellers_say(&self) -> &[Variable] {
        &self.sellers_say
    }

    pub fn unheard(&self) -> &[Variable] {
        &self.unheard
    }

    pub fn supports(&self) -> &[Support] {
        &self.supports
    }
}

fn kind(dossier: &Dossier) -> Option<String> {
    dossier.value(&Variable::new(Variable::KIND)).map(Value::to_string)
}

fn number(dossier: &Dossier, variable: &Variable) -> Option<f64> {
    Some(dossier.value(variable)?.as_number()?.value())
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::buying::condition::{Condition, Test};
    use crate::buying::criteria::{Comparison, Concern, Scale};
    use crate::buying::kind::{Kind, KindFact, KindName, Source};
    use crate::buying::offer::{Currency, Offer};
    use crate::buying::purchase::Purchase;
    use crate::buying::ranking::Part;
    use crate::listing::{FindingPlace, ItemId, Listing};
    use crate::search::{CounterpartyId, OrderId};
    use crate::task::TaskId;

    // sofas of three kinds by how soft they are, which an offer says, and how long they last, which is said of a kind
    fn prospects(kinds: &[(&str, Option<f64>, &[&str])]) -> Prospects {
        let wish = |name: &str, weight| {
            let scale = Scale::Even {
                nothing: Number::new(0.0),
                full: Number::new(100.0),
            };

            Wish::new(Concern::Fit, Variable::new(name), weight, scale, "")
        };
        let criteria = Criteria::new(
            Currency::new("AED"),
            Vec::new(),
            vec![wish("softness", 50), wish("lasts", 50)],
            Comparison::default(),
            Vec::new(),
            Number::new(1.0),
            Score::new(70),
        );
        let purchase = Purchase::new(TaskId::new(Uuid::from_u128(1))).decided_by(criteria.unwrap());

        let sofas = [("Alpha", 80.0), ("Beta", 70.0), ("Gamma", 10.0)];
        let listings = (1..).zip(sofas).map(|(number, (kind, softness))| {
            let shop = CounterpartyId::new("big-shop");
            let place = FindingPlace::new(OrderId::new(Uuid::from_u128(2)), u64::from(number));
            let attributes = BTreeMap::from([
                (Variable::new("kind"), Value::text(kind)),
                (Variable::new("softness"), Value::number(softness)),
            ]);

            Listing::new(
                purchase.task(),
                ListingNumber::new(number),
                ItemId::found(&shop, None, place),
                shop,
                place,
                kind,
                None,
            )
            .with_offer(Offer::new(None, attributes))
        });
        let listings = listings.collect::<Vec<_>>();
        let kinds = kinds.iter().map(|(name, lasts, unfound)| {
            let is_one =
                Condition::new(Variable::new("kind"), Test::OneOf(vec![Value::text(name)]));
            let facts = lasts.iter().map(|lasts| {
                let source = Source::new("it lasts", "https://tests.test");

                KindFact::new(Variable::new("lasts"), Value::number(*lasts), source)
            });
            let unfound = unfound.iter().map(|name| Variable::new(name)).collect();

            Kind::new(KindName::new(name), vec![is_one], facts.collect(), unfound).unwrap()
        });

        let dossiers = purchase.dossiers(&listings, &kinds.collect::<Vec<_>>(), &[], &[]);
        let ranking = purchase.ranking(&dossiers).unwrap();

        purchase.prospects(&ranking, &dossiers).unwrap()
    }

    #[test]
    fn a_kind_nobody_looked_up_may_lead_yet_until_it_is_looked_up_or_nobody_says() {
        let named = |prospects: &Prospects| {
            prospects.contenders().iter().map(Contender::words).collect::<Vec<_>>()
        };

        let alpha_only = prospects(&[("Alpha", Some(60.0), &[])]);
        let of_beta_only = prospects(&[("Beta", Some(90.0), &[])]);
        let not_found = prospects(&[("Alpha", None, &["lasts"]), ("Beta", Some(90.0), &[])]);

        assert_eq!(named(&alpha_only), Vec::<String>::new());
        assert_eq!(named(&not_found), Vec::<String>::new());
        assert_eq!(
            named(&of_beta_only),
            ["Alpha (#1, 53 now, up to 85): lasts not looked up"]
        );
        assert_eq!(prospects(&[]).unheard(), [Variable::new("lasts")]);
    }

    #[test]
    fn the_sellers_to_ask_are_those_whose_word_would_put_their_offer_in_the_lead_the_nearest_first()
    {
        let part = |name: &str, weight: u32, worth: Option<u32>| {
            let known = worth.map(|_| Known::new(Value::Flag(true), Origin::Offer));

            Part::restored(Variable::new(name), weight, known, worth.map(Score::new))
        };
        // each by how soft it is, and whether it says it was washed, whether it is torn and whether it folds
        let sofa = |number: u32, softness: u32, washed, whole, folds| {
            let parts = vec![
                part("softness", 60, Some(softness)),
                part("washed", 20, washed),
                part("whole", 10, whole),
                part("folds", 10, folds),
            ];

            Place::restored(
                ListingNumber::new(number),
                parts,
                Vec::new(),
                Vec::new(),
                true,
            )
        };
        let sellers_say = ["washed", "whole", "folds"].map(Variable::new);
        let asks = |lead: Place, others: Vec<Place>| {
            let places = [vec![lead.clone()], others].concat();
            let asks = Prospects::asks_of(
                &lead,
                &places,
                &BTreeMap::new(),
                Score::new(70),
                &sellers_say,
            );

            asks.iter()
                .map(|ask| {
                    let unsaid = ask.unsaid().iter().map(Variable::as_str).collect::<Vec<_>>();
                    format!(
                        "#{} {} to {}: {}",
                        ask.listing().value(),
                        ask.score().value(),
                        ask.at_best().value(),
                        unsaid.join(", ")
                    )
                })
                .collect::<Vec<_>>()
        };

        let others = vec![
            sofa(2, 80, None, Some(100), Some(100)),
            sofa(3, 80, Some(50), Some(100), None),
            sofa(4, 90, None, None, None),
            sofa(5, 60, None, None, None),
        ];
        let folds_untold = sofa(1, 80, Some(100), Some(100), None);

        assert_eq!(
            asks(folds_untold, others.clone()),
            ["#2 73 to 88: washed", "#4 64 to 87: washed, whole"]
        );
        assert_eq!(
            asks(sofa(1, 100, Some(100), Some(100), Some(100)), others),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_lead_rests_on_a_fact_of_its_kind_that_would_cost_it_the_lead() {
        let rests_on = |prospects: Prospects| {
            let supports = prospects.supports().iter();
            supports
                .map(|support| (support.variable().to_string(), support.other().value()))
                .collect::<Vec<_>>()
        };

        let carried = prospects(&[("Alpha", Some(50.0), &[]), ("Beta", Some(90.0), &[])]);
        let ahead_anyway = prospects(&[("Alpha", Some(90.0), &[]), ("Beta", Some(50.0), &[])]);

        assert_eq!(rests_on(carried), [("lasts".to_owned(), 1)]);
        assert_eq!(rests_on(ahead_anyway), []);
    }
}
