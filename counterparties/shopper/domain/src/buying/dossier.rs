use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use crate::buying::check::Check;
use crate::buying::criteria::Criteria;
use crate::buying::fair_price::FairPrice;
use crate::buying::kind::{Kind, KindName, Source};
use crate::buying::offer::{Currency, Money};
use crate::buying::seller_answer::SellerAnswer;
use crate::buying::value::{Number, Value, Variable};
use crate::listing::{Listing, ListingNumber, Mark};

// whose word a value is
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    // the counterparty's own typed values
    Offer,
    // what is true of every offer of its kind
    Kind { name: KindName, source: Source },
    // the offer's own words, read whole
    Check { says: String },
    // what its seller answered their person
    Seller { says: String },
    WorkedOut,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    value: Value,
    origin: Origin,
}

impl Known {
    pub fn new(value: Value, origin: Origin) -> Self {
        Self { value, origin }
    }

    pub fn value(&self) -> &Value {
        &self.value
    }

    pub fn origin(&self) -> &Origin {
        &self.origin
    }
}

// all that is known of one offer, whoever says it: what is found out of its kind stands over what its seller ticked, what
// its own words say, read whole, over both, and what its seller answers over all of them
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dossier {
    listing: ListingNumber,
    mark: Option<Mark>,
    known: BTreeMap<Variable, Known>,
    // how used a one each fact of its kind is told of
    told_of: BTreeMap<Variable, BTreeMap<Variable, Number>>,
    // what was looked for of its kind and nobody says
    unfound: BTreeSet<Variable>,
    doubts: Vec<String>,
    is_checked: bool,
}

impl Dossier {
    // an offer that asks this far below what such offers ask is more likely not what it seems than a bargain: nothing is
    // worked out from its price, and why is to be found out
    const TOO_GOOD: f64 = 25.0;

    pub fn new(
        listing: &Listing,
        kinds: &[Kind],
        check: Option<&Check>,
        currency: &Currency,
    ) -> Self {
        let offer = listing.offer();
        let mut doubts = Vec::new();

        let mut known = offer
            .attributes()
            .iter()
            .filter(|(variable, _)| !variable.is_worked_out())
            .map(|(variable, value)| (variable.clone(), Known::new(value.clone(), Origin::Offer)))
            .collect::<BTreeMap<_, _>>();

        match offer.price() {
            Some(price) if price.currency() == currency => {
                let price = Known::new(Value::Number(price.amount()), Origin::Offer);
                known.insert(Variable::new(Variable::PRICE), price);
            }
            Some(price) => {
                doubts.push(format!(
                    "it asks {price}, not a price in {}",
                    currency.as_str()
                ));
            }
            None => {}
        }

        let mut covering =
            kinds.iter().filter(|kind| kind.covers_offer(offer.attributes())).collect::<Vec<_>>();
        covering.sort_by_key(|kind| (Reverse(kind.covers().len()), kind.name()));

        let unfound = covering.iter().flat_map(|kind| kind.unfound()).cloned().collect();
        let mut told = BTreeMap::new();
        for (kind, fact) in
            covering.iter().flat_map(|kind| kind.facts().iter().map(move |fact| (*kind, fact)))
        {
            told.entry(fact.variable().clone()).or_insert((kind, fact));
        }

        let mut told_of = BTreeMap::new();
        for (variable, (kind, fact)) in told {
            if let Some(Known { value: said, .. }) = known.get(&variable)
                && matches!(said, Value::Flag(_) | Value::Text(_))
                && !said.is_same(fact.value())
            {
                doubts.push(format!(
                    "its seller says {variable} {said}, while of a {} it is said to be {}",
                    kind.name().as_str(),
                    fact.value()
                ));
            }

            let origin = Origin::Kind {
                name: kind.name().clone(),
                source: fact.source().clone(),
            };
            told_of.insert(variable.clone(), fact.told_of().clone());
            known.insert(variable, Known::new(fact.value().clone(), origin));
        }

        if let Some(check) = check {
            for correction in check.checked().corrections() {
                let origin = Origin::Check {
                    says: correction.says().to_owned(),
                };
                let corrected = Known::new(correction.value().clone(), origin);
                known.insert(correction.variable().clone(), corrected);
            }
            doubts.clear();
            doubts.extend(check.checked().doubts().iter().cloned());
        }

        Self {
            listing: listing.number(),
            mark: listing.mark(),
            known,
            told_of,
            unfound,
            doubts,
            is_checked: check.is_some(),
        }
    }

    // with what its seller answered, of whichever offers these are
    pub fn answered(self, answers: &[SellerAnswer]) -> Self {
        let mut answered = self;
        for answer in answers.iter().filter(|answer| answer.listing() == answered.listing) {
            let origin = Origin::Seller {
                says: answer.says().to_owned(),
            };
            let known = Known::new(answer.value().clone(), origin);
            answered.known.insert(answer.variable().clone(), known);
        }

        answered
    }

    // with what it costs in a year brought from the one it is told of to this one, as used as it will be halfway through the
    // time it is kept. What doesn't say how used a one it is told of can't be brought anywhere, and isn't known
    pub fn worn(self, criteria: &Criteria) -> Self {
        let mut worn = self;
        let numbers = worn
            .known
            .iter()
            .filter_map(|(variable, known)| Some((variable.clone(), known.value().as_number()?)));
        let own_use = numbers.collect::<BTreeMap<_, _>>();

        for cost in criteria.yearly_costs().iter().filter(|cost| cost.is_rising()) {
            let variable = cost.variable();
            let Some(known) = worn.known.get(variable) else {
                continue;
            };
            let (Origin::Kind { .. }, Some(told)) = (known.origin(), known.value().as_number())
            else {
                continue;
            };

            let told_of = worn.told_of.get(variable).cloned().unwrap_or_default();
            if told_of.is_empty() {
                worn.known.remove(variable);
                continue;
            }

            let years = criteria.comparison().years_between(&told_of, &own_use);
            let held = criteria.held_years().value() / 2.0;
            let cost = cost.after(told.value(), years.unwrap_or_default() + held);
            let own = Known::new(Value::number(cost.round()), known.origin().clone());
            worn.known.insert(variable.clone(), own);
        }

        worn
    }

    // with what follows from its fair price: how far below it the offer asks, what it loses in a year at the price it
    // asks, and what a year with it costs in all
    pub fn priced(self, fair: Option<&FairPrice>, criteria: &Criteria) -> Self {
        let mut priced = self;
        let price = priced.number(Variable::PRICE);

        if let (Some(price), Some(fair)) = (price, fair) {
            let below = (1.0 - price / fair.amount().value()) * 100.0;
            priced.work_out(Variable::FAIR_PRICE, fair.amount().value());

            if below >= Self::TOO_GOOD {
                priced.doubts.push(format!(
                    "it asks {below:.0}% less than such offers do, which has a reason somewhere"
                ));
                return priced;
            }
            priced.work_out(Variable::BELOW_FAIR, below);

            if let Some(loses) = fair.loses_percent() {
                let years = criteria.held_years().value();
                let loss = price * loses.value() / 100.0 / years;
                priced.work_out(Variable::LOSS_A_YEAR, loss);

                let costs = criteria.yearly_costs().iter();
                let costs = costs
                    .map(|cost| priced.number(cost.variable().as_str()))
                    .collect::<Option<Vec<_>>>();
                if let Some(costs) = costs {
                    priced.work_out(Variable::COST_A_YEAR, loss + costs.iter().sum::<f64>());
                }
            }
        }

        priced
    }

    fn work_out(&mut self, variable: &str, value: f64) {
        let value = Value::Number(Number::new(value.round()));

        self.known.insert(
            Variable::new(variable),
            Known::new(value, Origin::WorkedOut),
        );
    }

    fn number(&self, variable: &str) -> Option<f64> {
        Some(self.value(&Variable::new(variable))?.as_number()?.value())
    }

    pub fn price(&self, currency: &Currency) -> Option<Money> {
        let amount = self.value(&Variable::new(Variable::PRICE))?.as_number()?;

        Some(Money::new(amount, currency.clone()))
    }

    pub fn value(&self, variable: &Variable) -> Option<&Value> {
        self.known.get(variable).map(Known::value)
    }

    pub fn known(&self) -> &BTreeMap<Variable, Known> {
        &self.known
    }

    pub fn is_unfound(&self, variable: &Variable) -> bool {
        self.unfound.contains(variable)
    }

    pub fn listing(&self) -> ListingNumber {
        self.listing
    }

    pub fn mark(&self) -> Option<Mark> {
        self.mark
    }

    pub fn doubts(&self) -> &[String] {
        &self.doubts
    }

    pub fn is_checked(&self) -> bool {
        self.is_checked
    }
}
