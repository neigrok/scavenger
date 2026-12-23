use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::buying::condition::Condition;
use crate::buying::criteria::{Criteria, Score, Wish};
use crate::buying::dossier::{Dossier, Known};
use crate::buying::value::{Value, Variable};
use crate::listing::{ListingNumber, Mark};

// what one wish brings an offer
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    variable: Variable,
    // what the person buying calls it
    name: String,
    weight: u32,
    // none when nobody says, or says it in a way the wish can't measure
    known: Option<Known>,
    worth: Option<Score>,
}

impl Part {
    // what nobody says is worth a little, as it may well be so
    const UNSAID: f64 = 25.0;

    pub fn new(wish: &Wish, dossier: &Dossier) -> Self {
        let known = dossier.known().get(wish.variable());
        let worth = known.and_then(|known| wish.scale().worth(known.value()));

        Self::restored(
            wish.variable().clone(),
            wish.weight(),
            known.cloned(),
            worth,
        )
        .with_name(wish.name())
    }

    pub fn restored(
        variable: Variable,
        weight: u32,
        known: Option<Known>,
        worth: Option<Score>,
    ) -> Self {
        Self {
            name: variable.words(),
            variable,
            weight,
            known,
            worth,
        }
    }

    pub fn with_name(self, name: &str) -> Self {
        Self {
            name: name.to_owned(),
            ..self
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn variable(&self) -> &Variable {
        &self.variable
    }

    pub fn weight(&self) -> u32 {
        self.weight
    }

    pub fn known(&self) -> Option<&Known> {
        self.known.as_ref()
    }

    pub fn worth(&self) -> Option<Score> {
        self.worth
    }

    fn earned(&self) -> f64 {
        let worth = self.worth.map_or(Self::UNSAID, |worth| f64::from(worth.value()));

        worth * f64::from(self.weight)
    }
}

// an offer within every limit that can be told, and what each wish brings it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    listing: ListingNumber,
    parts: Vec<Part>,
    // the limits nobody says whether it is within
    unsaid: Vec<Condition>,
    doubts: Vec<String>,
    is_checked: bool,
}

impl Place {
    // an offer that may yet turn out to be out is held back by this many points for each thing it has to be and doesn't
    // say it is
    const HELD_BACK: f64 = 5.0;
    // an offer that needs more than this said well of it is a hope, not an advice
    const MOST_ASKED: usize = 2;

    pub fn restored(
        listing: ListingNumber,
        parts: Vec<Part>,
        unsaid: Vec<Condition>,
        doubts: Vec<String>,
        is_checked: bool,
    ) -> Self {
        Self {
            listing,
            parts,
            unsaid,
            doubts,
            is_checked,
        }
    }

    // the same offer, were each of these wishes worth that to it, or not known
    pub fn supposing(&self, worths: &BTreeMap<Variable, Option<Score>>) -> Self {
        let parts = self.parts.iter().cloned().map(|part| {
            let worth = worths.get(&part.variable).copied().unwrap_or(part.worth);

            Part { worth, ..part }
        });

        Self {
            parts: parts.collect(),
            ..self.clone()
        }
    }

    pub fn points(&self) -> f64 {
        self.points_without(None)
    }

    fn points_without(&self, without: Option<&Variable>) -> f64 {
        let parts = self.parts.iter().filter(|part| Some(part.variable()) != without);
        let (earned, weight) = parts.fold((0.0, 0.0), |(earned, weight), part| {
            (earned + part.earned(), weight + f64::from(part.weight()))
        });
        if weight == 0.0 {
            return 0.0;
        }

        let asked_for = self.unsaid.iter().filter(|limit| limit.is_asked_for()).count();

        (earned / weight - Self::HELD_BACK * asked_for as f64).max(0.0)
    }

    pub fn score(&self) -> Score {
        Score::new(self.points().round() as u32)
    }

    // what nobody says of it and its seller can, the weightiest first
    pub fn open_to(&self, sellers_say: &[Variable]) -> Vec<Variable> {
        let is_open = |part: &&Part| part.known.is_none() && sellers_say.contains(&part.variable);
        let mut open = self.parts.iter().filter(is_open).collect::<Vec<_>>();
        open.sort_by_key(|part| Reverse(part.weight));

        open.into_iter().map(|part| part.variable.clone()).collect()
    }

    // the same offer, were its seller to say all that can be wished for of these
    pub fn answered_well(&self, asked: &[Variable]) -> Self {
        let worths = asked.iter().map(|variable| (variable.clone(), Some(Score::FULL)));

        self.supposing(&worths.collect())
    }

    // what its seller has still to say well of for it to clear the bar, the weightiest first: nothing when it clears it as
    // it is, and none when what they can say wouldn't do
    pub fn short_of(&self, bar: Score, sellers_say: &[Variable]) -> Option<Vec<Variable>> {
        let open = self.open_to(sellers_say);
        let most = open.len().min(Self::MOST_ASKED);

        (0..=most)
            .map(|count| open.iter().take(count).cloned().collect::<Vec<_>>())
            .find(|asked| self.answered_well(asked).score() >= bar)
    }

    pub fn listing(&self) -> ListingNumber {
        self.listing
    }

    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    pub fn unsaid(&self) -> &[Condition] {
        &self.unsaid
    }

    pub fn doubts(&self) -> &[String] {
        &self.doubts
    }

    pub fn is_checked(&self) -> bool {
        self.is_checked
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reason {
    Limit(String),
    Disliked,
}

impl Reason {
    pub fn words(&self) -> &str {
        match self {
            Reason::Limit(limit) => limit,
            Reason::Disliked => "its person said no to it",
        }
    }
}

// an offer that is out, and the first limit it isn't within
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Excluded {
    listing: ListingNumber,
    reason: Reason,
    value: Option<Value>,
}

impl Excluded {
    pub fn listing(&self) -> ListingNumber {
        self.listing
    }

    pub fn reason(&self) -> &Reason {
        &self.reason
    }

    pub fn value(&self) -> Option<&Value> {
        self.value.as_ref()
    }
}

// something nobody says of the offers near the top: finding it out may change which of them leads
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gap {
    kind: Option<String>,
    variable: Variable,
    listings: Vec<ListingNumber>,
}

impl Gap {
    pub fn kind(&self) -> Option<&str> {
        self.kind.as_deref()
    }

    pub fn variable(&self) -> &Variable {
        &self.variable
    }

    pub fn listings(&self) -> &[ListingNumber] {
        &self.listings
    }
}

// a wish the lead rests on: were it nothing to its person, another offer would lead
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hinge {
    variable: Variable,
    leads_without: ListingNumber,
}

impl Hinge {
    pub fn variable(&self) -> &Variable {
        &self.variable
    }

    pub fn leads_without(&self) -> ListingNumber {
        self.leads_without
    }
}

// every offer of a purchase, judged by the same criteria: those within the limits best first, and why each other is out
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ranking {
    places: Vec<Place>,
    excluded: Vec<Excluded>,
    gaps: Vec<Gap>,
}

impl Ranking {
    // how far down what nobody says is worth finding out
    const NEAR_THE_TOP: usize = 20;

    pub fn new(dossiers: &[Dossier], criteria: &Criteria) -> Self {
        let mut places = Vec::new();
        let mut excluded = Vec::new();

        for dossier in dossiers {
            if dossier.mark() == Some(Mark::Disliked) {
                excluded.push(Excluded {
                    listing: dossier.listing(),
                    reason: Reason::Disliked,
                    value: None,
                });
                continue;
            }

            let broken = criteria.limits().iter().find_map(|limit| {
                let condition = limit.condition();
                let value = dossier.value(condition.variable())?;

                (condition.holds(value) == Some(false)).then_some((condition, value))
            });
            if let Some((condition, value)) = broken {
                excluded.push(Excluded {
                    listing: dossier.listing(),
                    reason: Reason::Limit(condition.to_string()),
                    value: Some(value.clone()),
                });
                continue;
            }

            let unsaid = criteria.limits().iter().map(|limit| limit.condition()).filter(|limit| {
                dossier.value(limit.variable()).and_then(|value| limit.holds(value)).is_none()
            });
            places.push(Place {
                listing: dossier.listing(),
                parts: criteria.wishes().iter().map(|wish| Part::new(wish, dossier)).collect(),
                unsaid: unsaid.cloned().collect(),
                doubts: dossier.doubts().to_vec(),
                is_checked: dossier.is_checked(),
            });
        }

        places.sort_by(|one, another| {
            another.points().total_cmp(&one.points()).then(one.listing.cmp(&another.listing))
        });
        let gaps = Self::gaps_of(&places, dossiers);

        Self {
            places,
            excluded,
            gaps,
        }
    }

    // what is unsaid near the top, the most often unsaid first; what an offer's own words may yet say included
    fn gaps_of(places: &[Place], dossiers: &[Dossier]) -> Vec<Gap> {
        let mut unsaid = BTreeMap::<(Option<String>, Variable), Vec<ListingNumber>>::new();

        for place in places.iter().take(Self::NEAR_THE_TOP) {
            let dossier = dossiers.iter().find(|dossier| dossier.listing() == place.listing);
            let kind = dossier
                .and_then(|dossier| dossier.value(&Variable::new(Variable::KIND)))
                .map(Value::to_string);
            let wishes = place.parts.iter().filter(|part| part.worth.is_none()).map(Part::variable);
            let limits = place.unsaid.iter().filter(|limit| limit.is_asked_for());
            let limits = limits.map(Condition::variable);

            for variable in wishes.chain(limits) {
                let gap = unsaid.entry((kind.clone(), variable.clone())).or_default();
                if gap.last() != Some(&place.listing) {
                    gap.push(place.listing);
                }
            }
        }

        let mut gaps = unsaid
            .into_iter()
            .map(|((kind, variable), listings)| Gap {
                kind,
                variable,
                listings,
            })
            .collect::<Vec<_>>();
        gaps.sort_by_key(|gap| Reverse(gap.listings.len()));

        gaps
    }

    pub fn places(&self) -> &[Place] {
        &self.places
    }

    pub fn excluded(&self) -> &[Excluded] {
        &self.excluded
    }

    pub fn gaps(&self) -> &[Gap] {
        &self.gaps
    }

    pub fn place(&self, listing: ListingNumber) -> Option<&Place> {
        self.places.iter().find(|place| place.listing == listing)
    }

    pub fn exclusion(&self, listing: ListingNumber) -> Option<&Excluded> {
        self.excluded.iter().find(|excluded| excluded.listing == listing)
    }

    // how many offers each reason keeps out, the most first
    pub fn reasons(&self) -> Vec<(&Reason, usize)> {
        let mut counts = BTreeMap::<&Reason, usize>::new();
        for excluded in &self.excluded {
            *counts.entry(&excluded.reason).or_default() += 1;
        }

        let mut reasons = counts.into_iter().collect::<Vec<_>>();
        reasons.sort_by_key(|(_, count)| Reverse(*count));

        reasons
    }

    pub fn hinges(&self) -> Vec<Hinge> {
        let Some(lead) = self.places.first() else {
            return Vec::new();
        };

        let wishes = lead.parts.iter().map(Part::variable);
        let hinges = wishes.filter_map(|variable| {
            let leads = self.places.iter().max_by(|one, another| {
                one.points_without(Some(variable))
                    .total_cmp(&another.points_without(Some(variable)))
                    .then(another.listing.cmp(&one.listing))
            })?;

            (leads.listing != lead.listing).then(|| Hinge {
                variable: variable.clone(),
                leads_without: leads.listing,
            })
        });

        hinges.collect()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use uuid::Uuid;

    use super::*;
    use crate::buying::condition::Test;
    use crate::buying::criteria::{Comparison, Concern, Limit, Scale};
    use crate::buying::dossier::Origin;
    use crate::buying::offer::{Currency, Money, Offer};
    use crate::buying::value::Number;
    use crate::listing::{FindingPlace, ItemId, Listing};
    use crate::search::{CounterpartyId, OrderId};
    use crate::task::TaskId;

    #[test]
    fn offers_within_the_limits_go_best_first_and_each_other_is_out_with_its_reason() {
        let criteria = Criteria::new(
            Currency::new("AED"),
            vec![
                Limit::new(
                    Condition::new(Variable::new("price"), Test::AtMost(Number::new(1000.0))),
                    "the budget",
                ),
                Limit::new(
                    Condition::new(
                        Variable::new("washable"),
                        Test::OneOf(vec![Value::Flag(true)]),
                    ),
                    "a small child",
                ),
            ],
            vec![
                Wish::new(
                    Concern::Fit,
                    Variable::new("price"),
                    1,
                    Scale::Even {
                        nothing: Number::new(1000.0),
                        full: Number::new(500.0),
                    },
                    "",
                ),
                Wish::new(
                    Concern::Fit,
                    Variable::new("width"),
                    3,
                    Scale::Even {
                        nothing: Number::new(100.0),
                        full: Number::new(200.0),
                    },
                    "",
                ),
            ],
            Comparison::default(),
            Vec::new(),
            Number::new(1.0),
            Score::new(70),
        )
        .unwrap();
        let sofa = |number: u32, price: f64, attributes: &[(&str, Value)]| {
            let place = FindingPlace::new(OrderId::new(Uuid::from_u128(1)), u64::from(number));
            let shop = CounterpartyId::new("shop");
            let attributes = attributes
                .iter()
                .map(|(name, value)| (Variable::new(name), value.clone()))
                .collect::<BTreeMap<_, _>>();
            let price = Money::new(Number::new(price), Currency::new("AED"));

            Listing::new(
                TaskId::new(Uuid::from_u128(1)),
                ListingNumber::new(number),
                ItemId::found(&shop, None, place),
                shop,
                place,
                "Sofa",
                None,
            )
            .with_offer(Offer::new(Some(price), attributes))
        };

        let washable = ("washable", Value::Flag(true));
        let sofas = [
            sofa(
                1,
                500.0,
                &[washable.clone(), ("width", Value::number(150.0))],
            ),
            sofa(
                2,
                1000.0,
                &[washable.clone(), ("width", Value::number(200.0))],
            ),
            sofa(
                3,
                1500.0,
                &[washable.clone(), ("width", Value::number(200.0))],
            ),
            sofa(4, 500.0, &[("width", Value::number(200.0))]),
            sofa(5, 750.0, &[washable]),
            sofa(6, 500.0, &[("washable", Value::Flag(false))]),
            sofa(7, 500.0, &[]).with_mark(Some(Mark::Disliked)),
        ];
        let dossiers = sofas
            .iter()
            .map(|sofa| Dossier::new(sofa, &[], None, criteria.currency()))
            .collect::<Vec<_>>();

        let ranking = Ranking::new(&dossiers, &criteria);

        let places = ranking.places().iter().map(|place| {
            (
                place.listing().value(),
                place.score().value(),
                place.unsaid().len(),
            )
        });
        assert_eq!(
            places.collect::<Vec<_>>(),
            [(4, 95, 1), (2, 75, 0), (1, 63, 0), (5, 31, 0)]
        );

        let reasons = ranking.reasons();
        let reasons = reasons.iter().map(|(reason, count)| (reason.words(), *count));
        assert_eq!(
            reasons.collect::<Vec<_>>(),
            [
                ("price at most 1000", 1),
                ("washable is yes", 1),
                ("its person said no to it", 1),
            ]
        );

        let gaps = ranking.gaps().iter().map(|gap| (gap.variable().as_str(), gap.listings()));
        assert_eq!(
            gaps.collect::<Vec<_>>(),
            [
                ("washable", &[ListingNumber::new(4)][..]),
                ("width", &[ListingNumber::new(5)][..]),
            ]
        );
    }

    #[test]
    fn an_offer_is_short_of_the_bar_by_the_weightiest_things_its_seller_has_not_said() {
        let part = |name: &str, weight: u32, worth: Option<u32>| {
            let known = worth.map(|_| Known::new(Value::Flag(true), Origin::Offer));

            Part::restored(Variable::new(name), weight, known, worth.map(Score::new))
        };
        let place = Place::restored(
            ListingNumber::new(1),
            vec![
                part("softness", 60, Some(80)),
                part("smells", 10, None),
                part("washed", 20, None),
                part("fire_safe", 10, None),
            ],
            Vec::new(),
            Vec::new(),
            true,
        );
        let sellers_say = ["smells", "washed"].map(Variable::new);

        let short_of = [50, 70, 80, 90].map(|bar| {
            let asked = place.short_of(Score::new(bar), &sellers_say)?;

            Some(asked.iter().map(ToString::to_string).collect::<Vec<_>>())
        });

        let named = |names: &[&str]| Some(names.iter().map(ToString::to_string).collect());
        assert_eq!(
            short_of,
            [
                named(&[]),
                named(&["washed"]),
                named(&["washed", "smells"]),
                None
            ]
        );
    }
}
