use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use shopper_domain::buying::advice::{Advice, Advised, Verdict};
use shopper_domain::buying::check::Correction;
use shopper_domain::buying::condition::{Condition, Test};
use shopper_domain::buying::criteria::{
    Comparison, Concern, Criteria, CriteriaError, Limit, PriceDriver, Scale, Score, SetAside, Wish,
    YearlyCost,
};
use shopper_domain::buying::dossier::{Known, Origin};
use shopper_domain::buying::kind::{KindFact, KindName, Source};
use shopper_domain::buying::offer::{Currency, Money, Offer};
use shopper_domain::buying::omission::Omission;
use shopper_domain::buying::prospects::Support;
use shopper_domain::buying::ranking::{Part, Place};
use shopper_domain::buying::value::{Number, Value, Variable};
use shopper_domain::listing::ListingNumber;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueDocument {
    Flag(bool),
    Number(f64),
    Text(String),
}

impl From<&Value> for ValueDocument {
    fn from(value: &Value) -> Self {
        match value {
            Value::Flag(flag) => Self::Flag(*flag),
            Value::Number(number) => Self::Number(number.value()),
            Value::Text(text) => Self::Text(text.clone()),
        }
    }
}

impl From<ValueDocument> for Value {
    fn from(document: ValueDocument) -> Self {
        match document {
            ValueDocument::Flag(flag) => Value::Flag(flag),
            ValueDocument::Number(number) => Value::number(number),
            ValueDocument::Text(text) => Value::text(&text),
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct MoneyDocument {
    amount: f64,
    currency: String,
}

impl From<&Money> for MoneyDocument {
    fn from(money: &Money) -> Self {
        Self {
            amount: money.amount().value(),
            currency: money.currency().as_str().to_owned(),
        }
    }
}

impl From<MoneyDocument> for Money {
    fn from(document: MoneyDocument) -> Self {
        Money::new(
            Number::new(document.amount),
            Currency::new(&document.currency),
        )
    }
}

#[derive(Serialize, Deserialize)]
pub struct OfferDocument {
    #[serde(default)]
    price: Option<MoneyDocument>,
    #[serde(default)]
    attributes: BTreeMap<String, ValueDocument>,
}

impl From<&Offer> for OfferDocument {
    fn from(offer: &Offer) -> Self {
        let attributes = offer.attributes().iter();

        Self {
            price: offer.price().map(MoneyDocument::from),
            attributes: attributes
                .map(|(variable, value)| (variable.to_string(), ValueDocument::from(value)))
                .collect(),
        }
    }
}

impl From<OfferDocument> for Offer {
    fn from(document: OfferDocument) -> Self {
        let attributes = document.attributes.into_iter();
        let attributes =
            attributes.map(|(name, value)| (Variable::new(&name), Value::from(value))).collect();

        Offer::new(document.price.map(Money::from), attributes)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum TestDocument {
    AtLeast(f64),
    AtMost(f64),
    OneOf(Vec<ValueDocument>),
    NoneOf(Vec<ValueDocument>),
}

#[derive(Serialize, Deserialize)]
pub struct ConditionDocument {
    variable: String,
    test: TestDocument,
}

impl From<&Condition> for ConditionDocument {
    fn from(condition: &Condition) -> Self {
        let listed = |values: &[Value]| values.iter().map(ValueDocument::from).collect();

        Self {
            variable: condition.variable().to_string(),
            test: match condition.test() {
                Test::AtLeast(least) => TestDocument::AtLeast(least.value()),
                Test::AtMost(most) => TestDocument::AtMost(most.value()),
                Test::OneOf(values) => TestDocument::OneOf(listed(values)),
                Test::NoneOf(values) => TestDocument::NoneOf(listed(values)),
            },
        }
    }
}

impl From<ConditionDocument> for Condition {
    fn from(document: ConditionDocument) -> Self {
        let listed = |values: Vec<ValueDocument>| values.into_iter().map(Value::from).collect();
        let test = match document.test {
            TestDocument::AtLeast(least) => Test::AtLeast(Number::new(least)),
            TestDocument::AtMost(most) => Test::AtMost(Number::new(most)),
            TestDocument::OneOf(values) => Test::OneOf(listed(values)),
            TestDocument::NoneOf(values) => Test::NoneOf(listed(values)),
        };

        Condition::new(Variable::new(&document.variable), test)
    }
}

#[derive(Serialize, Deserialize)]
struct LimitDocument {
    condition: ConditionDocument,
    why: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ScaleDocument {
    Even { nothing: f64, full: f64 },
    Graded(Vec<(ValueDocument, u32)>),
}

#[derive(Serialize, Deserialize)]
struct WishDocument {
    concern: String,
    variable: String,
    weight: u32,
    scale: ScaleDocument,
    why: String,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct CriteriaDocument {
    currency: String,
    limits: Vec<LimitDocument>,
    wishes: Vec<WishDocument>,
    alike: Vec<String>,
    // each variable, and how much of it a year adds
    drivers: Vec<(String, f64)>,
    yearly_costs: Vec<String>,
    // each of them that rises with use, and by how many percent a year
    #[serde(default)]
    rising: Vec<(String, f64)>,
    held_years: f64,
    bar: u32,
    // each variable, and why it isn't weighed
    set_aside: Vec<(String, String)>,
}

impl From<&Criteria> for CriteriaDocument {
    fn from(criteria: &Criteria) -> Self {
        let limits = criteria.limits().iter().map(|limit| LimitDocument {
            condition: ConditionDocument::from(limit.condition()),
            why: limit.why().to_owned(),
        });
        let wishes = criteria.wishes().iter().map(|wish| WishDocument {
            concern: wish.concern().name().to_owned(),
            variable: wish.variable().to_string(),
            weight: wish.weight(),
            scale: match wish.scale() {
                Scale::Even { nothing, full } => ScaleDocument::Even {
                    nothing: nothing.value(),
                    full: full.value(),
                },
                Scale::Graded(grades) => {
                    let grades = grades.iter();
                    let grades =
                        grades.map(|(value, score)| (ValueDocument::from(value), score.value()));

                    ScaleDocument::Graded(grades.collect())
                }
            },
            why: wish.why().to_owned(),
            name: Some(wish.name().to_owned()),
        });
        let set_aside = criteria.set_aside().iter();
        let set_aside =
            set_aside.map(|aside| (aside.variable().to_string(), aside.why().to_owned()));
        let comparison = criteria.comparison();
        let drivers = comparison.drivers().iter();
        let costs = criteria.yearly_costs();
        let rising = costs.iter().filter(|cost| cost.is_rising());

        Self {
            currency: criteria.currency().as_str().to_owned(),
            limits: limits.collect(),
            wishes: wishes.collect(),
            alike: comparison.alike().iter().map(ToString::to_string).collect(),
            drivers: drivers
                .map(|driver| (driver.variable().to_string(), driver.in_a_year().value()))
                .collect(),
            yearly_costs: costs.iter().map(|cost| cost.variable().to_string()).collect(),
            rising: rising
                .map(|cost| (cost.variable().to_string(), cost.rises().value()))
                .collect(),
            held_years: criteria.held_years().value(),
            bar: criteria.bar().value(),
            set_aside: set_aside.collect(),
        }
    }
}

impl TryFrom<CriteriaDocument> for Criteria {
    type Error = CriteriaError;

    fn try_from(document: CriteriaDocument) -> Result<Self, CriteriaError> {
        let variables =
            |names: Vec<String>| names.iter().map(|name| Variable::new(name)).collect::<Vec<_>>();

        let limits = document.limits.into_iter();
        let limits = limits.map(|limit| Limit::new(Condition::from(limit.condition), &limit.why));
        let wishes = document.wishes.into_iter().map(|wish| {
            let concern = Concern::named(&wish.concern)?;
            let scale = match wish.scale {
                ScaleDocument::Even { nothing, full } => Scale::Even {
                    nothing: Number::new(nothing),
                    full: Number::new(full),
                },
                ScaleDocument::Graded(grades) => {
                    let grades = grades.into_iter();
                    let grades =
                        grades.map(|(value, score)| (Value::from(value), Score::new(score)));

                    Scale::Graded(grades.collect())
                }
            };

            let variable = Variable::new(&wish.variable);
            let name = wish.name.unwrap_or_else(|| variable.words());

            Ok(Wish::new(concern, variable, wish.weight, scale, &wish.why).with_name(&name))
        });
        let wishes = wishes.collect::<Result<Vec<_>, CriteriaError>>()?;

        let drivers = document.drivers.iter().map(|(name, in_a_year)| {
            PriceDriver::new(Variable::new(name), Number::new(*in_a_year))
        });

        let yearly_costs = document.yearly_costs.iter().map(|name| {
            let rises = document.rising.iter().find(|(rising, _)| rising == name);
            let rises = rises.map(|(_, rises)| Number::new(*rises)).unwrap_or_default();

            YearlyCost::new(Variable::new(name), rises)
        });

        let set_aside = document.set_aside.iter();
        let set_aside = set_aside.map(|(name, why)| SetAside::new(Variable::new(name), why));

        let criteria = Criteria::new(
            Currency::new(&document.currency),
            limits.collect(),
            wishes,
            Comparison::new(variables(document.alike), drivers.collect()),
            yearly_costs.collect(),
            Number::new(document.held_years),
            Score::new(document.bar),
        )?;

        Ok(criteria.with_set_aside(set_aside.collect()))
    }
}

#[derive(Serialize, Deserialize)]
pub struct OmissionDocument {
    words: String,
    variable: String,
    why: String,
}

impl From<&Omission> for OmissionDocument {
    fn from(omission: &Omission) -> Self {
        Self {
            words: omission.words().to_owned(),
            variable: omission.variable().to_string(),
            why: omission.why().to_owned(),
        }
    }
}

impl From<OmissionDocument> for Omission {
    fn from(document: OmissionDocument) -> Self {
        Omission::new(
            &document.words,
            Variable::new(&document.variable),
            &document.why,
        )
    }
}

#[derive(Serialize, Deserialize)]
struct SourceDocument {
    says: String,
    url: String,
}

impl From<&Source> for SourceDocument {
    fn from(source: &Source) -> Self {
        Self {
            says: source.says().to_owned(),
            url: source.url().to_owned(),
        }
    }
}

impl From<SourceDocument> for Source {
    fn from(document: SourceDocument) -> Self {
        Source::new(&document.says, &document.url)
    }
}

#[derive(Serialize, Deserialize)]
pub struct KindFactDocument {
    variable: String,
    value: ValueDocument,
    source: SourceDocument,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    told_of: Vec<(String, f64)>,
}

impl From<&KindFact> for KindFactDocument {
    fn from(fact: &KindFact) -> Self {
        Self {
            variable: fact.variable().to_string(),
            value: ValueDocument::from(fact.value()),
            source: SourceDocument::from(fact.source()),
            told_of: fact
                .told_of()
                .iter()
                .map(|(variable, number)| (variable.to_string(), number.value()))
                .collect(),
        }
    }
}

impl From<KindFactDocument> for KindFact {
    fn from(document: KindFactDocument) -> Self {
        let told_of = document.told_of.iter();
        let told_of =
            told_of.map(|(variable, number)| (Variable::new(variable), Number::new(*number)));

        KindFact::new(
            Variable::new(&document.variable),
            Value::from(document.value),
            Source::from(document.source),
        )
        .with_told_of(told_of.collect())
    }
}

#[derive(Serialize, Deserialize)]
pub struct CorrectionDocument {
    variable: String,
    value: ValueDocument,
    says: String,
}

impl From<&Correction> for CorrectionDocument {
    fn from(correction: &Correction) -> Self {
        Self {
            variable: correction.variable().to_string(),
            value: ValueDocument::from(correction.value()),
            says: correction.says().to_owned(),
        }
    }
}

impl From<CorrectionDocument> for Correction {
    fn from(document: CorrectionDocument) -> Self {
        Correction::new(
            Variable::new(&document.variable),
            Value::from(document.value),
            &document.says,
        )
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum OriginDocument {
    Offer,
    Kind {
        name: String,
        source: SourceDocument,
    },
    Check {
        says: String,
    },
    Seller {
        says: String,
    },
    WorkedOut,
}

#[derive(Serialize, Deserialize)]
struct KnownDocument {
    value: ValueDocument,
    origin: OriginDocument,
}

impl From<&Known> for KnownDocument {
    fn from(known: &Known) -> Self {
        Self {
            value: ValueDocument::from(known.value()),
            origin: match known.origin() {
                Origin::Offer => OriginDocument::Offer,
                Origin::Kind { name, source } => OriginDocument::Kind {
                    name: name.as_str().to_owned(),
                    source: SourceDocument::from(source),
                },
                Origin::Check { says } => OriginDocument::Check { says: says.clone() },
                Origin::Seller { says } => OriginDocument::Seller { says: says.clone() },
                Origin::WorkedOut => OriginDocument::WorkedOut,
            },
        }
    }
}

impl From<KnownDocument> for Known {
    fn from(document: KnownDocument) -> Self {
        let origin = match document.origin {
            OriginDocument::Offer => Origin::Offer,
            OriginDocument::Kind { name, source } => Origin::Kind {
                name: KindName::new(&name),
                source: Source::from(source),
            },
            OriginDocument::Check { says } => Origin::Check { says },
            OriginDocument::Seller { says } => Origin::Seller { says },
            OriginDocument::WorkedOut => Origin::WorkedOut,
        };

        Known::new(Value::from(document.value), origin)
    }
}

#[derive(Serialize, Deserialize)]
struct PartDocument {
    variable: String,
    #[serde(default)]
    name: Option<String>,
    weight: u32,
    known: Option<KnownDocument>,
    worth: Option<u32>,
}

// what speaks for an offer was a single text before it was a line for each thing
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum LinesDocument {
    Lines(Vec<String>),
    Text(Option<String>),
}

impl LinesDocument {
    fn lines(self) -> Vec<String> {
        match self {
            LinesDocument::Lines(lines) => lines,
            LinesDocument::Text(text) => text.into_iter().collect(),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct AdvisedDocument {
    listing: u32,
    name: String,
    speaks_for: LinesDocument,
    speaks_against: LinesDocument,
    #[serde(default)]
    to_ask: Vec<String>,
    price: Option<MoneyDocument>,
    fair_price: Option<MoneyDocument>,
    loss_a_year: Option<MoneyDocument>,
    cost_a_year: Option<MoneyDocument>,
    parts: Vec<PartDocument>,
    unsaid: Vec<ConditionDocument>,
    doubts: Vec<String>,
    is_checked: bool,
    only_if: Vec<String>,
}

impl From<&Advised> for AdvisedDocument {
    fn from(offer: &Advised) -> Self {
        let place = offer.place();
        let parts = place.parts().iter().map(|part| PartDocument {
            variable: part.variable().to_string(),
            name: Some(part.name().to_owned()),
            weight: part.weight(),
            known: part.known().map(KnownDocument::from),
            worth: part.worth().map(Score::value),
        });

        Self {
            listing: offer.listing().value(),
            name: offer.name().to_owned(),
            speaks_for: LinesDocument::Lines(offer.speaks_for().to_vec()),
            speaks_against: LinesDocument::Lines(offer.speaks_against().to_vec()),
            to_ask: offer.to_ask().to_vec(),
            price: offer.price().map(MoneyDocument::from),
            fair_price: offer.fair_price().map(MoneyDocument::from),
            loss_a_year: offer.loss_a_year().map(MoneyDocument::from),
            cost_a_year: offer.cost_a_year().map(MoneyDocument::from),
            parts: parts.collect(),
            unsaid: place.unsaid().iter().map(ConditionDocument::from).collect(),
            doubts: place.doubts().to_vec(),
            is_checked: place.is_checked(),
            only_if: offer.only_if().iter().map(ToString::to_string).collect(),
        }
    }
}

impl From<AdvisedDocument> for Advised {
    fn from(document: AdvisedDocument) -> Self {
        let parts = document.parts.into_iter().map(|part| {
            let variable = Variable::new(&part.variable);
            let name = part.name.unwrap_or_else(|| variable.words());
            let known = part.known.map(Known::from);

            Part::restored(variable, part.weight, known, part.worth.map(Score::new))
                .with_name(&name)
        });
        let place = Place::restored(
            ListingNumber::new(document.listing),
            parts.collect(),
            document.unsaid.into_iter().map(Condition::from).collect(),
            document.doubts,
            document.is_checked,
        );

        Advised::restored(
            &document.name,
            document.speaks_for.lines(),
            document.speaks_against.lines(),
            document.to_ask,
            document.price.map(Money::from),
            document.fair_price.map(Money::from),
            document.loss_a_year.map(Money::from),
            document.cost_a_year.map(Money::from),
            place,
            document.only_if.iter().map(|variable| Variable::new(variable)).collect(),
        )
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum VerdictDocument {
    Take {
        lead: Box<AdvisedDocument>,
        runner_up: Option<Box<AdvisedDocument>>,
    },
    NothingYet {
        nearest: Option<Box<AdvisedDocument>>,
    },
}

#[derive(Serialize, Deserialize)]
struct SupportDocument {
    variable: String,
    known: KnownDocument,
    other: u32,
    other_kind: String,
    of_other: KnownDocument,
}

impl From<&Support> for SupportDocument {
    fn from(support: &Support) -> Self {
        Self {
            variable: support.variable().to_string(),
            known: KnownDocument::from(support.known()),
            other: support.other().value(),
            other_kind: support.other_kind().to_owned(),
            of_other: KnownDocument::from(support.of_other()),
        }
    }
}

impl From<SupportDocument> for Support {
    fn from(document: SupportDocument) -> Self {
        Support::restored(
            Variable::new(&document.variable),
            Known::from(document.known),
            ListingNumber::new(document.other),
            &document.other_kind,
            Known::from(document.of_other),
        )
    }
}

#[derive(Serialize, Deserialize)]
pub struct AdviceDocument {
    words: String,
    verdict: VerdictDocument,
    // an advice kept before these were told has neither
    ask_first: Option<Box<AdvisedDocument>>,
    #[serde(default)]
    rests_on: Vec<SupportDocument>,
    bar: u32,
    // each concern, and its share of the decision
    judged_by: Vec<(String, u32)>,
    seen: usize,
    kept_out: Vec<(String, usize)>,
    unfinished: Vec<String>,
    left_open: Vec<String>,
}

impl From<&Advice> for AdviceDocument {
    fn from(advice: &Advice) -> Self {
        let boxed = |offer: &Advised| Box::new(AdvisedDocument::from(offer));
        let judged_by = advice.judged_by().iter();
        let judged_by = judged_by.map(|(concern, share)| (concern.name().to_owned(), *share));

        Self {
            words: advice.words().to_owned(),
            verdict: match advice.verdict() {
                Verdict::Take { lead, runner_up } => VerdictDocument::Take {
                    lead: boxed(lead),
                    runner_up: runner_up.as_deref().map(boxed),
                },
                Verdict::NothingYet { nearest } => VerdictDocument::NothingYet {
                    nearest: nearest.as_ref().map(boxed),
                },
            },
            ask_first: advice.ask_first().map(boxed),
            rests_on: advice.rests_on().iter().map(SupportDocument::from).collect(),
            bar: advice.bar().value(),
            judged_by: judged_by.collect(),
            seen: advice.seen(),
            kept_out: advice.kept_out().to_vec(),
            unfinished: advice.unfinished().to_vec(),
            left_open: advice.left_open().to_vec(),
        }
    }
}

impl TryFrom<AdviceDocument> for Advice {
    type Error = CriteriaError;

    fn try_from(document: AdviceDocument) -> Result<Self, CriteriaError> {
        let judged_by = document.judged_by.iter();
        let judged_by = judged_by.map(|(name, share)| Ok((Concern::named(name)?, *share)));
        let verdict = match document.verdict {
            VerdictDocument::Take { lead, runner_up } => Verdict::Take {
                lead: Advised::from(*lead),
                runner_up: runner_up.map(|offer| Box::new(Advised::from(*offer))),
            },
            VerdictDocument::NothingYet { nearest } => Verdict::NothingYet {
                nearest: nearest.map(|offer| Advised::from(*offer)),
            },
        };

        Ok(Advice::restored(
            &document.words,
            verdict,
            document.ask_first.map(|offer| Box::new(Advised::from(*offer))),
            document.rests_on.into_iter().map(Support::from).collect(),
            Score::new(document.bar),
            judged_by.collect::<Result<Vec<_>, _>>()?,
            document.seen,
            document.kept_out,
            document.unfinished,
            document.left_open,
        ))
    }
}
