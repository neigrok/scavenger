use crate::buying::check::Check;
use crate::buying::criteria::Criteria;
use crate::buying::dossier::Dossier;
use crate::buying::fair_price::FairPrices;
use crate::buying::kind::Kind;
use crate::buying::offer::Currency;
use crate::buying::omission::{Heard, Omission, Stage};
use crate::buying::prospects::Prospects;
use crate::buying::ranking::Ranking;
use crate::buying::seller_answer::SellerAnswer;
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
    // what a sceptical reader of the criteria ever found their person's words to ask for beside them
    omissions: Vec<Omission>,
    heard: Heard,
    version: u32,
}

impl Purchase {
    pub fn new(task: TaskId) -> Self {
        Self {
            task,
            criteria: None,
            omissions: Vec::new(),
            heard: Heard::default(),
            version: 1,
        }
    }

    pub fn restored(
        task: TaskId,
        criteria: Option<Criteria>,
        omissions: Vec<Omission>,
        heard: Heard,
        version: u32,
    ) -> Self {
        Self {
            task,
            criteria,
            omissions,
            heard,
            version,
        }
    }

    pub fn decided_by(self, criteria: Criteria) -> Self {
        Self {
            criteria: Some(criteria),
            version: self.version + 1,
            ..self
        }
    }

    // a sceptic asked again always finds one thing more: the criteria are read once at each stage, and again only when their
    // person has told more since
    pub fn is_read(&self, stage: Stage, told: usize) -> bool {
        self.heard.at(stage) >= told
    }

    // what was found before stays, whatever is found now: it is open until the criteria settle it
    pub fn read_by_sceptic(self, stage: Stage, told: usize, found: Vec<Omission>) -> Self {
        let mut omissions = self.omissions;
        for omission in found {
            if omissions.iter().all(|before| before.variable() != omission.variable()) {
                omissions.push(omission);
            }
        }

        Self {
            omissions,
            heard: self.heard.with(stage, told),
            version: self.version + 1,
            ..self
        }
    }

    // all that is known of each offer, its fair price included once there are criteria to read prices by
    pub fn dossiers(
        &self,
        listings: &[Listing],
        kinds: &[Kind],
        checks: &[Check],
        answers: &[SellerAnswer],
    ) -> Vec<Dossier> {
        let priced_in = |listing: &Listing| match (&self.criteria, listing.offer().price()) {
            (Some(criteria), _) => criteria.currency().clone(),
            (None, Some(price)) => price.currency().clone(),
            (None, None) => Currency::new(""),
        };
        let dossiers = listings
            .iter()
            .map(|listing| {
                let check = checks.iter().find(|check| check.is_of(listing));

                Dossier::new(listing, kinds, check, &priced_in(listing)).answered(answers)
            })
            .collect::<Vec<_>>();

        let Some(criteria) = &self.criteria else {
            return dossiers;
        };
        let dossiers =
            dossiers.into_iter().map(|dossier| dossier.worn(criteria)).collect::<Vec<_>>();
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

    pub fn omissions(&self) -> &[Omission] {
        &self.omissions
    }

    pub fn heard(&self) -> Heard {
        self.heard
    }

    // those the criteria neither weigh nor set aside
    pub fn open_omissions(&self) -> Vec<&Omission> {
        let settles = |omission: &Omission| {
            self.criteria.as_ref().is_some_and(|criteria| criteria.settles(omission))
        };

        self.omissions.iter().filter(|omission| !settles(omission)).collect()
    }

    pub fn version(&self) -> u32 {
        self.version
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use uuid::Uuid;

    use super::*;
    use crate::buying::condition::{Condition, Test};
    use crate::buying::criteria::{
        Comparison, Concern, PriceDriver, Scale, Score, SetAside, Wish, YearlyCost,
    };
    use crate::buying::kind::{KindFact, KindName, Source};
    use crate::buying::offer::Offer;
    use crate::buying::value::{Number, Value, Variable};
    use crate::listing::{FindingPlace, ItemId, ListingNumber};
    use crate::search::{CounterpartyId, OrderId};

    #[test]
    fn what_wears_costs_each_offer_by_its_own_use_and_isnt_known_of_a_figure_that_names_none() {
        let repairs = Variable::new("repairs_a_year");
        let power = Variable::new("power_a_year");
        let scale = Scale::Even {
            nothing: Number::new(100.0),
            full: Number::new(0.0),
        };
        let criteria = Criteria::new(
            Currency::new("AED"),
            Vec::new(),
            vec![Wish::new(Concern::Cost, repairs.clone(), 10, scale, "")],
            Comparison::new(
                vec![Variable::new("kind")],
                vec![
                    PriceDriver::new(Variable::new("year"), Number::new(-1.0)),
                    PriceDriver::new(Variable::new("km"), Number::new(10_000.0)),
                    PriceDriver::new(Variable::new("trim"), Number::default()),
                ],
            ),
            vec![
                YearlyCost::new(repairs.clone(), Number::new(100.0)),
                YearlyCost::new(power.clone(), Number::default()),
            ],
            Number::new(2.0),
            Score::new(70),
        )
        .unwrap();
        let purchase = Purchase::new(TaskId::new(Uuid::from_u128(1))).decided_by(criteria.clone());

        let bus = |number: u32, year: f64, km: f64| {
            let shop = CounterpartyId::new("big-shop");
            let place = FindingPlace::new(OrderId::new(Uuid::from_u128(1)), number.into());
            let item = ItemId::found(&shop, None, place);
            let said = BTreeMap::from([
                (Variable::new("kind"), Value::text("Big bus")),
                (Variable::new("year"), Value::number(year)),
                (Variable::new("km"), Value::number(km)),
            ]);

            Listing::new(
                purchase.task(),
                ListingNumber::new(number),
                item,
                shop,
                place,
                "Big bus",
                None,
            )
            .with_offer(Offer::new(None, said))
        };
        let buses = [
            bus(1, 2020.0, 50_000.0),
            bus(2, 2018.0, 70_000.0),
            bus(3, 2022.0, 30_000.0),
        ];

        let kind = |told_of: BTreeMap<Variable, Number>| {
            let is_one = Test::OneOf(vec![Value::text("Big bus")]);
            let source = Source::new("Repairs are 1000 a year", "https://buses.test");
            let facts = vec![
                KindFact::new(repairs.clone(), Value::number(1000.0), source.clone())
                    .with_told_of(told_of),
                KindFact::new(power.clone(), Value::number(300.0), source),
            ];
            let covers = vec![Condition::new(Variable::new("kind"), is_one)];

            Kind::new(KindName::new("Big bus"), covers, facts, Vec::new()).unwrap()
        };
        let told = kind(BTreeMap::from([
            (Variable::new("year"), Number::new(2020.0)),
            (Variable::new("km"), Number::new(50_000.0)),
        ]));
        let untold = kind(BTreeMap::new());
        let figures = |kind: &Kind, variable: &Variable| {
            let dossiers = purchase.dossiers(&buses, std::slice::from_ref(kind), &[], &[]);
            let figures = dossiers.iter().map(|dossier| dossier.value(variable).cloned());

            figures.map(|value| value?.as_number().map(Number::value)).collect::<Vec<_>>()
        };

        assert_eq!(
            figures(&told, &repairs),
            [Some(2000.0), Some(8000.0), Some(500.0)]
        );
        assert_eq!(figures(&told, &power), [Some(300.0); 3]);
        assert_eq!(figures(&untold, &repairs), [None; 3]);

        assert_eq!(criteria.of_unsaid_use(&told), None);
        assert_eq!(criteria.of_unsaid_use(&untold), Some(&repairs));
    }

    #[test]
    fn what_a_sceptic_finds_is_open_until_settled_and_they_read_again_only_once_more_is_told() {
        let criteria = |variable: &str| {
            let scale = Scale::Even {
                nothing: Number::new(0.0),
                full: Number::new(100.0),
            };
            Criteria::new(
                Currency::new("AED"),
                Vec::new(),
                vec![Wish::new(
                    Concern::Fit,
                    Variable::new(variable),
                    10,
                    scale,
                    "to nap on",
                )],
                Comparison::default(),
                Vec::new(),
                Number::new(1.0),
                Score::new(70),
            )
            .unwrap()
        };
        let omission = |variable: &str| Omission::new("my cat", Variable::new(variable), "torn");
        let open = |purchase: &Purchase| {
            let open = purchase.open_omissions().into_iter();
            open.map(|omission| omission.variable().to_string()).collect::<Vec<_>>()
        };

        let written = Purchase::new(TaskId::new(Uuid::from_u128(1)))
            .decided_by(criteria("softness"))
            .read_by_sceptic(
                Stage::Written,
                1,
                vec![omission("tears"), omission("smells")],
            );
        let settled = written.clone().decided_by(
            criteria("tears")
                .with_set_aside(vec![SetAside::new(Variable::new("smells"), "it is washed")]),
        );
        let changed_back = settled.clone().decided_by(criteria("softness"));

        assert_eq!(open(&written), ["tears", "smells"]);
        assert_eq!(open(&settled), [""; 0]);
        assert_eq!(open(&changed_back), ["tears", "smells"]);

        assert!(settled.is_read(Stage::Written, 1));
        assert!(!settled.is_read(Stage::Finalists, 1));
        assert!(!settled.is_read(Stage::Written, 2));
    }
}
