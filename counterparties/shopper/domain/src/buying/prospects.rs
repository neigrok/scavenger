use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::buying::criteria::{Criteria, Score, Wish};
use crate::buying::dossier::{Dossier, Known, Origin};
use crate::buying::ranking::{Place, Ranking};
use crate::buying::value::{Number, Value, Variable};
use crate::listing::ListingNumber;

// a kind that may lead yet: its best offer would, were what nobody has looked up of it as good as the best of the others.
// What its ad may still say, unread, is held against neither it nor the lead
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contender {
    kind: String,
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
            self.kind,
            self.listing.value(),
            self.score.value(),
            self.at_best.value(),
            unsaid.join(", ")
        )
    }

    pub fn kind(&self) -> &str {
        &self.kind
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
    of_other: Known,
}

impl Support {
    pub fn variable(&self) -> &Variable {
        &self.variable
    }

    pub fn known(&self) -> &Known {
        &self.known
    }

    pub fn other(&self) -> ListingNumber {
        self.other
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
        let least_costs = criteria.yearly_costs().iter().filter_map(|cost| {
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
        for part in criteria.yearly_costs() {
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

// how far a ranking can be trusted: what looking things up may change in it, and what its lead rests on
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prospects {
    contenders: Vec<Contender>,
    // what is weighed though nobody says it of any offer
    unheard: Vec<Variable>,
    supports: Vec<Support>,
}

impl Prospects {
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
                kind: kind.clone(),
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

        let weighed = criteria.wishes().iter().map(Wish::variable).chain(criteria.yearly_costs());
        let unheard = weighed.filter(|variable| {
            !variable.is_worked_out()
                && dossiers.iter().all(|dossier| dossier.value(variable).is_none())
        });

        Self {
            contenders,
            unheard: unheard.cloned().collect(),
            supports: Self::supports_of(lead, ranking, &dossiers_by_listing, criteria),
        }
    }

    fn supports_of(
        lead: &Place,
        ranking: &Ranking,
        dossiers: &BTreeMap<ListingNumber, &Dossier>,
        criteria: &Criteria,
    ) -> Vec<Support> {
        let leading = dossiers.get(&lead.listing());
        let other = ranking.places().iter().find_map(|place| {
            let dossier = dossiers.get(&place.listing())?;

            (kind(dossier) != leading.and_then(|leading| kind(leading))).then_some((place, dossier))
        });
        let (Some(leading), Some((place, other))) = (leading, other) else {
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
                    && criteria.yearly_costs().contains(variable)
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
                    of_other: of_other.clone(),
                });
            }
        }

        supports
    }

    // the kinds that may lead yet, the one that may go furthest first; the leading kind too, while something of it is open
    pub fn contenders(&self) -> &[Contender] {
        &self.contenders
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
    use crate::buying::criteria::{Comparison, Scale};
    use crate::buying::kind::{Kind, KindFact, KindName, Source};
    use crate::buying::offer::{Currency, Offer};
    use crate::buying::purchase::Purchase;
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

            Wish::new(Variable::new(name), weight, scale, "")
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
        let purchase = Purchase::new(TaskId::new(Uuid::from_u128(1)))
            .decided_by(criteria.unwrap(), Vec::new());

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

        let dossiers = purchase.dossiers(&listings, &kinds.collect::<Vec<_>>(), &[]);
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
