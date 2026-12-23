use std::collections::BTreeMap;
use std::fmt;

use crate::buying::condition::Condition;
use crate::buying::kind::Kind;
use crate::buying::offer::Currency;
use crate::buying::omission::Omission;
use crate::buying::value::{Number, Value, Variable};

// from 0 to 100
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Score(u32);

impl Score {
    pub const FULL: Score = Score(100);

    pub fn new(value: u32) -> Self {
        Self(value.min(Self::FULL.0))
    }

    pub fn value(self) -> u32 {
        self.0
    }

    pub fn share(self) -> f64 {
        f64::from(self.0) / f64::from(Self::FULL.0)
    }
}

// what an offer must be: one that isn't is out, however good the rest of it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limit {
    condition: Condition,
    why: String,
}

impl Limit {
    pub fn new(condition: Condition, why: &str) -> Self {
        Self {
            condition,
            why: why.trim().to_owned(),
        }
    }

    pub fn condition(&self) -> &Condition {
        &self.condition
    }

    pub fn why(&self) -> &str {
        &self.why
    }
}

// how good a value is
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scale {
    // worth nothing at one figure and all at another, evenly in between: which of them is larger says which way is better
    Even { nothing: Number, full: Number },
    // each value named is worth its own; any other is worth nothing
    Graded(Vec<(Value, Score)>),
}

impl Scale {
    // none when the value is of a sort the scale can't measure
    pub fn worth(&self, value: &Value) -> Option<Score> {
        match (self, value) {
            (Scale::Even { nothing, full }, Value::Number(number)) => {
                let span = full.value() - nothing.value();
                let share = (number.value() - nothing.value()) / span;

                Some(Score::new((share.clamp(0.0, 1.0) * 100.0).round() as u32))
            }
            (Scale::Even { .. }, Value::Text(_) | Value::Flag(_)) => None,
            (Scale::Graded(grades), value) => {
                let grade = grades.iter().find(|(graded, _)| graded.is_same(value));

                Some(grade.map_or(Score::default(), |(_, score)| *score))
            }
        }
    }
}

impl fmt::Display for Scale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Scale::Even { nothing, full } => write!(f, "nothing at {nothing}, all at {full}"),
            Scale::Graded(grades) => {
                let grades =
                    grades.iter().map(|(value, score)| format!("{value} {}", score.value()));

                write!(f, "{}", grades.collect::<Vec<_>>().join(", "))
            }
        }
    }
}

// what can go wrong with anything that is bought, whatever it is. A purchase is decided once it has an answer to each
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Concern {
    Harm,
    Failure,
    Fit,
    Cost,
    Parting,
    Past,
}

impl Concern {
    pub const ALL: [Concern; 6] = [
        Concern::Harm,
        Concern::Failure,
        Concern::Fit,
        Concern::Cost,
        Concern::Parting,
        Concern::Past,
    ];

    pub fn named(name: &str) -> Result<Self, CriteriaError> {
        let named = Self::ALL.into_iter().find(|concern| concern.name() == name);

        named.ok_or_else(|| CriteriaError::NoSuchConcern(name.to_owned()))
    }

    pub fn name(&self) -> &'static str {
        match self {
            Concern::Harm => "harm",
            Concern::Failure => "failure",
            Concern::Fit => "fit",
            Concern::Cost => "cost",
            Concern::Parting => "parting",
            Concern::Past => "past",
        }
    }

    pub fn asks(&self) -> &'static str {
        match self {
            Concern::Harm => "how badly could it hurt those who use it, when the worst happens",
            Concern::Failure => {
                "how often does such a thing break, how early and how badly, whatever the repair costs"
            }
            Concern::Fit => "does it do what they need every day: room, comfort, strength, ease",
            Concern::Cost => "what does it take to buy, run and keep",
            Concern::Parting => "how soon and for how much does it go when they are done with it",
            Concern::Past => "what has this very one been through, and who vouches for it",
        }
    }
}

// what makes one offer better than another, which concern it answers, and how much it matters beside the rest
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wish {
    concern: Concern,
    variable: Variable,
    weight: u32,
    scale: Scale,
    why: String,
    // what the person buying calls it
    name: String,
}

impl Wish {
    pub fn new(concern: Concern, variable: Variable, weight: u32, scale: Scale, why: &str) -> Self {
        Self {
            concern,
            name: variable.words(),
            variable,
            weight,
            scale,
            why: why.trim().to_owned(),
        }
    }

    pub fn with_name(self, name: &str) -> Self {
        Self {
            name: name.trim().to_owned(),
            ..self
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn variable(&self) -> &Variable {
        &self.variable
    }

    pub fn concern(&self) -> Concern {
        self.concern
    }

    pub fn weight(&self) -> u32 {
        self.weight
    }

    pub fn scale(&self) -> &Scale {
        &self.scale
    }

    pub fn why(&self) -> &str {
        &self.why
    }
}

// something they asked for, or a whole concern by its name, that the purchase isn't decided by, and why not: they are told so
// with the advice
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetAside {
    variable: Variable,
    why: String,
}

impl SetAside {
    pub fn new(variable: Variable, why: &str) -> Self {
        Self {
            variable,
            why: why.trim().to_owned(),
        }
    }

    pub fn variable(&self) -> &Variable {
        &self.variable
    }

    pub fn why(&self) -> &str {
        &self.why
    }
}

// something that moves the price among offers of a kind, and how much of it a year of use adds: a model year is a year
// further behind, -1, and the kilometres are those driven
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PriceDriver {
    variable: Variable,
    in_a_year: Number,
}

impl PriceDriver {
    pub fn new(variable: Variable, in_a_year: Number) -> Self {
        Self {
            variable,
            in_a_year,
        }
    }

    pub fn variable(&self) -> &Variable {
        &self.variable
    }

    pub fn in_a_year(&self) -> Number {
        self.in_a_year
    }

    // whether use moves it: a trim moves the price as well, and stays what it is
    pub fn is_of_use(&self) -> bool {
        self.in_a_year != Number::default()
    }
}

// what having one costs in a year beside what it loses, in the purchase's currency, and by how many percent that rises with
// each year of use: what wears costs more to keep up the more worn it is
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YearlyCost {
    variable: Variable,
    rises: Number,
}

impl YearlyCost {
    pub fn new(variable: Variable, rises: Number) -> Self {
        Self { variable, rises }
    }

    pub fn variable(&self) -> &Variable {
        &self.variable
    }

    pub fn rises(&self) -> Number {
        self.rises
    }

    pub fn is_rising(&self) -> bool {
        self.rises > Number::default()
    }

    // what it comes to after so many years more of use, or fewer, than the figure is told of
    pub fn after(&self, told: f64, years: f64) -> f64 {
        told * (1.0 + self.rises.value() / 100.0).powf(years)
    }
}

impl fmt::Display for YearlyCost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.is_rising() {
            true => write!(f, "{} (rises {}% a year of use)", self.variable, self.rises),
            false => write!(f, "{}", self.variable),
        }
    }
}

// which offers' prices are read against each other: those alike in these variables, by what moves the price among them
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comparison {
    alike: Vec<Variable>,
    drivers: Vec<PriceDriver>,
}

impl Comparison {
    pub fn new(alike: Vec<Variable>, drivers: Vec<PriceDriver>) -> Self {
        Self { alike, drivers }
    }

    pub fn alike(&self) -> &[Variable] {
        &self.alike
    }

    pub fn drivers(&self) -> &[PriceDriver] {
        &self.drivers
    }

    // how many years more of use one has seen than another, by all that both say of it. None when they share nothing
    pub fn years_between(
        &self,
        less: &BTreeMap<Variable, Number>,
        more: &BTreeMap<Variable, Number>,
    ) -> Option<f64> {
        let years = self.drivers.iter().filter(|driver| driver.is_of_use()).filter_map(|driver| {
            let from = less.get(&driver.variable)?;
            let to = more.get(&driver.variable)?;

            Some((to.value() - from.value()) / driver.in_a_year.value())
        });
        let years = years.collect::<Vec<_>>();

        (!years.is_empty()).then(|| years.iter().sum::<f64>() / years.len() as f64)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CriteriaError {
    #[error("nothing is wished for: without a wish no offer is better than another")]
    NoWishes,
    #[error("\"{0}\" is wished for twice: say it once, with its whole weight")]
    WishedTwice(Variable),
    #[error("\"{variable}\" weighs {weight}: a weight is 1 to {most}", most = Criteria::MOST_WEIGHT)]
    Weight { variable: Variable, weight: u32 },
    #[error("\"{variable}\" is worth nothing and all at the same figure, {figure}")]
    FlatScale { variable: Variable, figure: Number },
    #[error("\"{0}\" is graded with no values")]
    NoGrades(Variable),
    #[error("\"{0}\" is no concern: they are harm, failure, fit, cost, parting and past")]
    NoSuchConcern(String),
    #[error(
        "the offers are held for {0} years: say how long they are kept before they are sold on, more than none"
    )]
    Held(Number),
    #[error("\"{variable}\" rises {rises}% with each year of use: say 0 to 100", rises = .0.rises, variable = .0.variable)]
    Rises(YearlyCost),
    #[error(
        "\"{0}\" rises with use, and nothing says what a year of use is: name in price_drivers what a year adds"
    )]
    NoUse(Variable),
}

// what decides a purchase, as its person's situation has it: the limits an offer has to be within, what makes one within
// them better than another, how prices are read, and how good is good enough
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Criteria {
    currency: Currency,
    limits: Vec<Limit>,
    wishes: Vec<Wish>,
    comparison: Comparison,
    yearly_costs: Vec<YearlyCost>,
    held_years: Number,
    bar: Score,
    set_aside: Vec<SetAside>,
}

impl Criteria {
    pub const MOST_WEIGHT: u32 = 100;

    pub fn new(
        currency: Currency,
        limits: Vec<Limit>,
        wishes: Vec<Wish>,
        comparison: Comparison,
        yearly_costs: Vec<YearlyCost>,
        held_years: Number,
        bar: Score,
    ) -> Result<Self, CriteriaError> {
        if wishes.is_empty() {
            return Err(CriteriaError::NoWishes);
        }

        for (index, wish) in wishes.iter().enumerate() {
            let variable = wish.variable();

            if wishes.iter().take(index).any(|before| before.variable() == variable) {
                return Err(CriteriaError::WishedTwice(variable.clone()));
            }

            if wish.weight() == 0 || wish.weight() > Self::MOST_WEIGHT {
                return Err(CriteriaError::Weight {
                    variable: variable.clone(),
                    weight: wish.weight(),
                });
            }

            match wish.scale() {
                Scale::Even { nothing, full } if nothing == full => {
                    return Err(CriteriaError::FlatScale {
                        variable: variable.clone(),
                        figure: *full,
                    });
                }
                Scale::Graded(grades) if grades.is_empty() => {
                    return Err(CriteriaError::NoGrades(variable.clone()));
                }
                Scale::Even { .. } | Scale::Graded(_) => {}
            }
        }

        for cost in &yearly_costs {
            if !(0.0..=100.0).contains(&cost.rises.value()) {
                return Err(CriteriaError::Rises(cost.clone()));
            }

            if cost.is_rising() && !comparison.drivers.iter().any(PriceDriver::is_of_use) {
                return Err(CriteriaError::NoUse(cost.variable.clone()));
            }
        }

        if held_years <= Number::default() {
            return Err(CriteriaError::Held(held_years));
        }

        Ok(Self {
            currency,
            limits,
            wishes,
            comparison,
            yearly_costs,
            held_years,
            bar,
            set_aside: Vec::new(),
        })
    }

    pub fn with_set_aside(self, set_aside: Vec<SetAside>) -> Self {
        Self { set_aside, ..self }
    }

    // the concerns no wish answers and nobody gave a reason to leave
    pub fn unanswered(&self) -> Vec<Concern> {
        let is_answered = |concern: &Concern| {
            let is_wished = self.wishes.iter().any(|wish| wish.concern == *concern);
            let mut set_aside = self.set_aside.iter().map(SetAside::variable);

            is_wished || set_aside.any(|variable| variable.as_str() == concern.name())
        };

        Concern::ALL.into_iter().filter(|concern| !is_answered(concern)).collect()
    }

    // how much of the decision each concern is, of 100
    pub fn shares(&self) -> Vec<(Concern, u32)> {
        let whole = self.wishes.iter().map(Wish::weight).sum::<u32>();
        let shares = Concern::ALL.into_iter().map(|concern| {
            let wishes = self.wishes.iter().filter(|wish| wish.concern == concern);
            let weight = wishes.map(Wish::weight).sum::<u32>();

            (concern, (weight * 100 + whole / 2) / whole)
        });

        shares.collect()
    }

    // whether what was left out is weighed now, or set aside for a reason
    pub fn settles(&self, omission: &Omission) -> bool {
        let set_aside = self.set_aside.iter().map(SetAside::variable);

        self.variables()
            .into_iter()
            .chain(set_aside)
            .any(|variable| variable == omission.variable())
    }

    // as they are read back to whoever sets or changes them
    pub fn words(&self) -> String {
        let limits = self.limits.iter().map(|limit| format!("{} ({})", limit.condition, limit.why));
        let wishes = self.wishes.iter().map(|wish| {
            format!(
                "{} weighs {} for {}: {} ({})",
                wish.variable,
                wish.weight,
                wish.concern.name(),
                wish.scale,
                wish.why
            )
        });
        let listed = |lines: Vec<String>| match lines.as_slice() {
            [] => "none".to_owned(),
            lines => lines.join("\n- "),
        };

        let shares = self.shares().into_iter();
        let shares = shares.map(|(concern, share)| format!("{} {share}%", concern.name()));

        let costs = ["what it loses".to_owned()].into_iter();
        let costs = costs.chain(self.yearly_costs.iter().map(ToString::to_string));
        let set_aside = self.set_aside.iter();
        let set_aside = set_aside.map(|aside| format!("{} ({})", aside.variable, aside.why));

        format!(
            "Limits, in {}:\n- {}\nWishes:\n- {}\nTogether: {}.\nA year with it costs: {}.\nSet aside:\n- {}\n\
             It is good enough from {} of 100, and is kept for {} years.",
            self.currency.as_str(),
            listed(limits.collect()),
            listed(wishes.collect()),
            shares.collect::<Vec<_>>().join(", "),
            costs.collect::<Vec<_>>().join(" + "),
            listed(set_aside.collect()),
            self.bar.value(),
            self.held_years
        )
    }

    // every variable an offer is judged or priced by
    pub fn variables(&self) -> Vec<&Variable> {
        let limits = self.limits.iter().map(|limit| limit.condition.variable());
        let wishes = self.wishes.iter().map(|wish| &wish.variable);
        let drivers = self.comparison.drivers.iter().map(|driver| &driver.variable);
        let asked = limits
            .chain(wishes)
            .chain(&self.comparison.alike)
            .chain(drivers)
            .chain(self.yearly_costs.iter().map(YearlyCost::variable));

        let mut variables = Vec::new();
        for variable in asked {
            if !variables.contains(&variable) {
                variables.push(variable);
            }
        }

        variables
    }

    pub fn currency(&self) -> &Currency {
        &self.currency
    }

    pub fn limits(&self) -> &[Limit] {
        &self.limits
    }

    pub fn wishes(&self) -> &[Wish] {
        &self.wishes
    }

    pub fn comparison(&self) -> &Comparison {
        &self.comparison
    }

    pub fn yearly_costs(&self) -> &[YearlyCost] {
        &self.yearly_costs
    }

    // the first fact of a kind that tells what such a thing costs in a year, and not how used a one that is
    pub fn of_unsaid_use<'a>(&self, kind: &'a Kind) -> Option<&'a Variable> {
        let mut rising = self.yearly_costs.iter().filter(|cost| cost.is_rising());

        rising.find_map(|cost| {
            let fact = kind.facts().iter().find(|fact| *fact.variable() == cost.variable)?;
            let mut drivers = self.comparison.drivers.iter().filter(|driver| driver.is_of_use());
            let says_use = drivers.any(|driver| fact.told_of().contains_key(&driver.variable));

            (!says_use).then(|| fact.variable())
        })
    }

    pub fn held_years(&self) -> Number {
        self.held_years
    }

    pub fn bar(&self) -> Score {
        self.bar
    }

    pub fn set_aside(&self) -> &[SetAside] {
        &self.set_aside
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scale_measures_a_value_between_its_ends_or_by_its_grades() {
        let cheap = Scale::Even {
            nothing: Number::new(100.0),
            full: Number::new(50.0),
        };
        let seller = Scale::Graded(vec![
            (Value::text("owner"), Score::new(100)),
            (Value::text("dealer"), Score::new(40)),
        ]);

        let prices =
            [120.0, 100.0, 60.0, 50.0, 10.0].map(|price| cheap.worth(&Value::number(price)));
        let sellers = ["Owner", "dealer", "robot"].map(|name| seller.worth(&Value::text(name)));

        assert_eq!(
            prices.map(|worth| worth.map(Score::value)),
            [0, 0, 80, 100, 100].map(Some)
        );
        assert_eq!(
            sellers.map(|worth| worth.map(Score::value)),
            [100, 40, 0].map(Some)
        );
        assert_eq!(cheap.worth(&Value::text("cheap")), None);
    }

    #[test]
    fn criteria_that_cannot_tell_offers_apart_are_refused_with_what_is_wrong() {
        let even = |nothing: f64, full: f64| Scale::Even {
            nothing: Number::new(nothing),
            full: Number::new(full),
        };
        let wish = |name: &str, weight: u32, scale: Scale| {
            Wish::new(Concern::Fit, Variable::new(name), weight, scale, "")
        };
        let criteria = |wishes: Vec<Wish>| {
            Criteria::new(
                Currency::new("AED"),
                Vec::new(),
                wishes,
                Comparison::default(),
                Vec::new(),
                Number::new(1.0),
                Score::new(70),
            )
        };

        let refused = [
            criteria(Vec::new()),
            criteria(vec![
                wish("km", 1, even(9.0, 1.0)),
                wish("KM", 2, even(9.0, 1.0)),
            ]),
            criteria(vec![wish("km", 0, even(9.0, 1.0))]),
            criteria(vec![wish("km", 1, even(9.0, 9.0))]),
            criteria(vec![wish("colour", 1, Scale::Graded(Vec::new()))]),
        ]
        .map(|criteria| criteria.unwrap_err().to_string());

        assert_eq!(
            refused,
            [
                "nothing is wished for: without a wish no offer is better than another",
                "\"km\" is wished for twice: say it once, with its whole weight",
                "\"km\" weighs 0: a weight is 1 to 100",
                "\"km\" is worth nothing and all at the same figure, 9",
                "\"colour\" is graded with no values",
            ]
        );
    }

    #[test]
    fn a_concern_is_answered_by_a_wish_or_by_a_reason_to_leave_it_and_takes_its_share_of_the_whole()
    {
        let wish = |concern: Concern, name: &str, weight: u32| {
            let scale = Scale::Graded(vec![(Value::Flag(true), Score::new(100))]);

            Wish::new(concern, Variable::new(name), weight, scale, "")
        };
        let criteria = Criteria::new(
            Currency::new("AED"),
            Vec::new(),
            vec![
                wish(Concern::Harm, "fire_safe", 30),
                wish(Concern::Fit, "seats_three", 20),
                wish(Concern::Fit, "washable", 10),
                wish(Concern::Cost, "price", 40),
            ],
            Comparison::default(),
            Vec::new(),
            Number::new(1.0),
            Score::new(70),
        );
        let new_sofa = SetAside::new(Variable::new("past"), "it is new");
        let criteria = criteria.unwrap().with_set_aside(vec![new_sofa]);

        assert_eq!(criteria.unanswered(), [Concern::Failure, Concern::Parting]);
        assert_eq!(
            criteria.shares().into_iter().map(|(_, share)| share).collect::<Vec<_>>(),
            [30, 0, 30, 40, 0, 0]
        );
    }
}
