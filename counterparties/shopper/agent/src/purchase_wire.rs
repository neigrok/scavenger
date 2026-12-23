use serde::Deserialize;
use serde_json::{Value as Json, json};
use shopper_domain::buying::advice::{AdviceDraft, AdvisedDraft};
use shopper_domain::buying::check::{Checked, Correction};
use shopper_domain::buying::condition::{Condition, Test};
use shopper_domain::buying::criteria::{
    Comparison, Concern, Criteria, CriteriaError, Limit, PriceDriver, Scale, Score, SetAside, Wish,
    YearlyCost,
};
use shopper_domain::buying::kind::{Kind, KindError, KindFact, KindName, Source};
use shopper_domain::buying::offer::Currency;
use shopper_domain::buying::offer_table::OfferQuery;
use shopper_domain::buying::omission::Omission;
use shopper_domain::buying::seller_answer::SellerAnswer;
use shopper_domain::buying::value::{Number, Value, Variable};
use shopper_domain::listing::ListingNumber;
use shopper_domain::task::TaskId;
use time::OffsetDateTime;

#[derive(Debug, thiserror::Error)]
pub enum PurchaseInError {
    #[error(
        "nothing is asked of {0:?}: give at_least, at_most, one_of or none_of, and more than one of them if all must hold"
    )]
    EmptyCondition(String),
    #[error(
        "{0:?} has no scale: give nothing and full, the figures it is worth nothing and all at, or grades for its values"
    )]
    NoScale(String),
    #[error(
        "#{listing} is given {given} lines where {most} are read: keep the weightiest",
        most = AdvisedIn::MOST_LINES
    )]
    ManyLines { listing: u32, given: usize },
    #[error(
        "{0:?} is too long for a line on a phone: say it in {most} characters or fewer, one thing a line",
        most = AdvisedIn::LONGEST_LINE
    )]
    LongLine(String),
    #[error(transparent)]
    Criteria(#[from] CriteriaError),
    #[error(transparent)]
    Kind(#[from] KindError),
}

#[derive(Clone, Deserialize)]
#[serde(untagged)]
enum ValueIn {
    Flag(bool),
    Number(serde_json::Number),
    Text(String),
}

impl ValueIn {
    fn schema() -> Json {
        json!({ "anyOf": [{ "type": "number" }, { "type": "boolean" }, { "type": "string" }] })
    }

    // a figure too large to count with is kept as it is written
    fn value(&self) -> Value {
        match self {
            ValueIn::Flag(flag) => Value::Flag(*flag),
            ValueIn::Number(number) => match number.as_f64() {
                Some(figure) => Value::number(figure),
                None => Value::text(&number.to_string()),
            },
            ValueIn::Text(text) => Value::text(text),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConditionIn {
    variable: String,
    at_least: Option<f64>,
    at_most: Option<f64>,
    one_of: Option<Vec<ValueIn>>,
    none_of: Option<Vec<ValueIn>>,
}

impl ConditionIn {
    fn schema() -> Json {
        json!({
            "type": "object",
            "properties": {
                "variable": { "type": "string" },
                "at_least": { "type": "number" },
                "at_most": { "type": "number" },
                "one_of": { "type": "array", "items": ValueIn::schema() },
                "none_of": { "type": "array", "items": ValueIn::schema(), "description": "What it must not be. An offer that doesn't say passes, with the question left open." }
            },
            "required": ["variable"],
            "additionalProperties": false
        })
    }

    fn conditions(&self) -> Result<Vec<Condition>, PurchaseInError> {
        let listed = |values: &Vec<ValueIn>| values.iter().map(ValueIn::value).collect::<Vec<_>>();
        let tests = [
            self.at_least.map(|least| Test::AtLeast(Number::new(least))),
            self.at_most.map(|most| Test::AtMost(Number::new(most))),
            self.one_of.as_ref().map(|values| Test::OneOf(listed(values))),
            self.none_of.as_ref().map(|values| Test::NoneOf(listed(values))),
        ];
        let conditions = tests
            .into_iter()
            .flatten()
            .map(|test| Condition::new(Variable::new(&self.variable), test))
            .collect::<Vec<_>>();

        if conditions.is_empty() {
            return Err(PurchaseInError::EmptyCondition(self.variable.clone()));
        }

        Ok(conditions)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LimitIn {
    condition: ConditionIn,
    why: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GradeIn {
    value: ValueIn,
    score: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WishIn {
    concern: String,
    variable: String,
    weight: u32,
    nothing: Option<f64>,
    full: Option<f64>,
    grades: Option<Vec<GradeIn>>,
    name: String,
    why: String,
}

impl WishIn {
    fn wish(&self) -> Result<Wish, PurchaseInError> {
        let scale = match (self.nothing, self.full, &self.grades) {
            (Some(nothing), Some(full), None) => Scale::Even {
                nothing: Number::new(nothing),
                full: Number::new(full),
            },
            (None, None, Some(grades)) => {
                let grades =
                    grades.iter().map(|grade| (grade.value.value(), Score::new(grade.score)));

                Scale::Graded(grades.collect())
            }
            (_, _, _) => return Err(PurchaseInError::NoScale(self.variable.clone())),
        };

        Ok(Wish::new(
            Concern::named(&self.concern)?,
            Variable::new(&self.variable),
            self.weight,
            scale,
            &self.why,
        )
        .with_name(&self.name))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PriceDriverIn {
    variable: String,
    in_a_year: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct YearlyCostIn {
    variable: String,
    rises: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetAsideIn {
    variable: String,
    why: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetCriteriaIn {
    currency: String,
    limits: Vec<LimitIn>,
    wishes: Vec<WishIn>,
    alike: Vec<String>,
    price_drivers: Vec<PriceDriverIn>,
    yearly_costs: Vec<YearlyCostIn>,
    held_years: f64,
    bar: Option<u32>,
    #[serde(default)]
    set_aside: Vec<SetAsideIn>,
}

impl SetCriteriaIn {
    const BAR: u32 = 70;

    pub fn schema() -> Json {
        let concerns =
            Concern::ALL.map(|concern| format!("{}: {}?", concern.name(), concern.asks()));
        let concerns = format!(
            "The one it answers. Each concern takes a wish, or its own name in set_aside. {}",
            concerns.join(" ")
        );

        json!({
            "type": "object",
            "properties": {
                "currency": { "type": "string", "description": "What they pay in, as an ISO code: \"AED\"." },
                "limits": {
                    "type": "array",
                    "description": "What puts an offer out whatever else it has: what they can't pay past, what would hurt someone, what they said they won't have. Everything else is a wish.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "condition": ConditionIn::schema(),
                            "why": { "type": "string", "description": "Why it rules an offer out, in their language: they read it." }
                        },
                        "required": ["condition", "why"],
                        "additionalProperties": false
                    }
                },
                "wishes": {
                    "type": "array",
                    "description": "What makes one offer within the limits better than another: a variable that can be measured or looked up, how much it weighs, and what its values are worth.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "concern": { "type": "string", "enum": Concern::ALL.map(|concern| concern.name()), "description": concerns },
                            "variable": { "type": "string" },
                            "weight": { "type": "integer", "description": "1 to 100, beside the other wishes: by how much they would regret it, not by how often they named it." },
                            "nothing": { "type": "number", "description": "For a figure: where it is worth nothing. Which of the two is larger says which way is better." },
                            "full": { "type": "number", "description": "For a figure: where it is worth all, and more of it is worth no more." },
                            "grades": {
                                "type": "array",
                                "description": "For words, or yes and no: what each value is worth, 0 to 100. One left out is worth nothing.",
                                "items": {
                                    "type": "object",
                                    "properties": { "value": ValueIn::schema(), "score": { "type": "integer" } },
                                    "required": ["value", "score"],
                                    "additionalProperties": false
                                }
                            },
                            "name": { "type": "string", "description": "What they would call it, in their language, in one to three words: \"quiet at night\". They read it beside its value." },
                            "why": { "type": "string", "description": "What of theirs it stands for, in their language: they read it." }
                        },
                        "required": ["concern", "variable", "weight", "name", "why"],
                        "additionalProperties": false
                    }
                },
                "alike": { "type": "array", "items": { "type": "string" }, "description": "The variables whose values make offers alike enough to read their prices against each other: usually [\"kind\"]." },
                "price_drivers": {
                    "type": "array",
                    "description": "What moves the price among those, and how much of it a year of use adds: a model year is -1, distance is what they drive in a year. Empty for a thing sold new.",
                    "items": {
                        "type": "object",
                        "properties": { "variable": { "type": "string" }, "in_a_year": { "type": "number" } },
                        "required": ["variable", "in_a_year"],
                        "additionalProperties": false
                    }
                },
                "yearly_costs": {
                    "type": "array",
                    "description": "What having it costs in a year beside what it loses, in the same currency. cost_a_year adds them up, for an offer that has all of them.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "variable": { "type": "string", "description": "\"power_a_year\"." },
                            "rises": { "type": "number", "description": "By how many percent it rises with each year of use. 0 for what stays the same however old it is. What wears costs more to repair and service each year: look up by how much. Each offer is then charged by its own age and use." }
                        },
                        "required": ["variable", "rises"],
                        "additionalProperties": false
                    }
                },
                "held_years": { "type": "number", "description": "How long they will keep it before they sell it on or replace it." },
                "bar": { "type": "integer", "description": "The score from which an offer is good enough to advise, 70 unless there is a reason." },
                "set_aside": {
                    "type": "array",
                    "description": "What they asked for that you don't weigh, or a whole concern by its name, each with the reason: nobody publishes it, or it is the same of all in front. They read it with the advice, so weigh it if it can be.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "variable": { "type": "string" },
                            "why": { "type": "string", "description": "Why, in their language." }
                        },
                        "required": ["variable", "why"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["currency", "limits", "wishes", "alike", "price_drivers", "yearly_costs", "held_years"],
            "additionalProperties": false
        })
    }

    pub fn criteria(&self) -> Result<Criteria, PurchaseInError> {
        let mut limits = Vec::new();
        for limit in &self.limits {
            let conditions = limit.condition.conditions()?;
            limits
                .extend(conditions.into_iter().map(|condition| Limit::new(condition, &limit.why)));
        }
        let wishes = self.wishes.iter().map(WishIn::wish).collect::<Result<Vec<_>, _>>()?;

        let variables =
            |names: &[String]| names.iter().map(|name| Variable::new(name)).collect::<Vec<_>>();
        let drivers = self.price_drivers.iter().map(|driver| {
            PriceDriver::new(
                Variable::new(&driver.variable),
                Number::new(driver.in_a_year),
            )
        });
        let comparison = Comparison::new(variables(&self.alike), drivers.collect());

        let yearly_costs = self.yearly_costs.iter();
        let yearly_costs = yearly_costs
            .map(|cost| YearlyCost::new(Variable::new(&cost.variable), Number::new(cost.rises)));

        let set_aside = self.set_aside.iter();
        let set_aside =
            set_aside.map(|aside| SetAside::new(Variable::new(&aside.variable), &aside.why));

        let criteria = Criteria::new(
            Currency::new(&self.currency),
            limits,
            wishes,
            comparison,
            yearly_costs.collect(),
            Number::new(self.held_years),
            Score::new(self.bar.unwrap_or(Self::BAR)),
        )?;

        Ok(criteria.with_set_aside(set_aside.collect()))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ToldOfIn {
    variable: String,
    value: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KindFactIn {
    variable: String,
    value: ValueIn,
    #[serde(default)]
    told_of: Vec<ToldOfIn>,
    says: String,
    url: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoteKindIn {
    name: String,
    covers: Vec<ConditionIn>,
    facts: Vec<KindFactIn>,
    #[serde(default)]
    not_found: Vec<String>,
}

impl NoteKindIn {
    pub fn schema() -> Json {
        json!({
            "type": "object",
            "properties": {
                "name": { "type": "string", "description": "What it is called, with the years or the trim it stands for: \"Dell U4025QW\"." },
                "covers": { "type": "array", "items": ConditionIn::schema(), "description": "What an offer says of itself when it is one, all of it: its kind as the offers spell it, and the years or the trim where the facts differ by them." },
                "facts": {
                    "type": "array",
                    "description": "What is true of every one of them, under the names the criteria use.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "variable": { "type": "string" },
                            "value": ValueIn::schema(),
                            "told_of": {
                                "type": "array",
                                "description": "For a yearly cost that rises with use, and needless otherwise: how used a one the figure is of, by the names of the price drivers, as an offer would say it. An average over many years is of the middle of them.",
                                "items": {
                                    "type": "object",
                                    "properties": { "variable": { "type": "string" }, "value": { "type": "number" } },
                                    "required": ["variable", "value"],
                                    "additionalProperties": false
                                }
                            },
                            "says": { "type": "string", "description": "What the page says of it, in its own words." },
                            "url": { "type": "string", "description": "The page, by the address you read it at." }
                        },
                        "required": ["variable", "value", "says", "url"],
                        "additionalProperties": false
                    }
                },
                "not_found": { "type": "array", "items": { "type": "string" }, "description": "What you looked for of it and no page says: it counts as unknown from then on, and they see that nobody says it." }
            },
            "required": ["name", "covers", "facts"],
            "additionalProperties": false
        })
    }

    pub fn kind(&self) -> Result<Kind, PurchaseInError> {
        let covers =
            self.covers.iter().map(ConditionIn::conditions).collect::<Result<Vec<_>, _>>()?;
        let facts = self.facts.iter().map(|fact| {
            let told_of = fact.told_of.iter();
            let told_of =
                told_of.map(|told| (Variable::new(&told.variable), Number::new(told.value)));

            KindFact::new(
                Variable::new(&fact.variable),
                fact.value.value(),
                Source::new(&fact.says, &fact.url),
            )
            .with_told_of(told_of.collect())
        });

        Ok(Kind::new(
            KindName::new(&self.name),
            covers.concat(),
            facts.collect(),
            self.not_found.iter().map(|name| Variable::new(name)).collect(),
        )?)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SellerAnswerIn {
    variable: String,
    value: ValueIn,
    says: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoteSellerAnswersIn {
    listing: u32,
    answers: Vec<SellerAnswerIn>,
}

impl NoteSellerAnswersIn {
    pub fn schema() -> Json {
        json!({
            "type": "object",
            "properties": {
                "listing": { "type": "integer", "description": "The number of the offer whose seller it was." },
                "answers": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "variable": { "type": "string", "description": "The name it is judged by, exactly; price for what they would let it go for." },
                            "value": ValueIn::schema(),
                            "says": { "type": "string", "description": "The words you were told it in, copied." }
                        },
                        "required": ["variable", "value", "says"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["listing", "answers"],
            "additionalProperties": false
        })
    }

    pub fn listing(&self) -> ListingNumber {
        ListingNumber::new(self.listing)
    }

    pub fn answers(&self, task: TaskId, now: OffsetDateTime) -> Vec<SellerAnswer> {
        let answers = self.answers.iter().map(|answer| {
            SellerAnswer::new(
                task,
                self.listing(),
                Variable::new(&answer.variable),
                answer.value.value(),
                &answer.says,
                now,
            )
        });

        answers.collect()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadOffersIn {
    #[serde(default)]
    conditions: Vec<ConditionIn>,
    sorted_by: Option<String>,
    is_descending: Option<bool>,
    columns: Vec<String>,
    skip: Option<usize>,
    most: Option<usize>,
}

impl ReadOffersIn {
    const MOST: usize = 30;

    pub fn schema() -> Json {
        json!({
            "type": "object",
            "properties": {
                "conditions": { "type": "array", "items": ConditionIn::schema(), "description": "Only the offers of which all of these hold; one that doesn't say is left out." },
                "sorted_by": { "type": "string", "description": "A variable, \"price\" unless said." },
                "is_descending": { "type": "boolean" },
                "columns": { "type": "array", "items": { "type": "string" }, "description": "The variables to show beside each title." },
                "skip": { "type": "integer" },
                "most": { "type": "integer", "description": "30 unless said, 60 at most." }
            },
            "required": ["columns"],
            "additionalProperties": false
        })
    }

    pub fn query(&self) -> Result<OfferQuery, PurchaseInError> {
        let conditions =
            self.conditions.iter().map(ConditionIn::conditions).collect::<Result<Vec<_>, _>>()?;

        Ok(OfferQuery::new(
            conditions.concat(),
            Variable::new(self.sorted_by.as_deref().unwrap_or(Variable::PRICE)),
            self.is_descending.unwrap_or(false),
            self.columns.iter().map(|column| Variable::new(column)).collect(),
            self.skip.unwrap_or(0),
            self.most.unwrap_or(Self::MOST),
        ))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RankOffersIn {
    #[serde(default)]
    explain: Vec<u32>,
}

impl RankOffersIn {
    pub fn schema() -> Json {
        json!({
            "type": "object",
            "properties": {
                "explain": { "type": "array", "items": { "type": "integer" }, "description": "Offers to say more of: where each stands, or what keeps it out." }
            },
            "additionalProperties": false
        })
    }

    pub fn explain(&self) -> Vec<ListingNumber> {
        self.explain.iter().map(|number| ListingNumber::new(*number)).collect()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AdvisedIn {
    listing: u32,
    name: String,
    speaks_for: Vec<String>,
    #[serde(default)]
    speaks_against: Vec<String>,
    #[serde(default)]
    to_ask: Vec<String>,
}

impl AdvisedIn {
    // each is read on a phone, a line at a time
    const MOST_LINES: usize = 4;
    const LONGEST_LINE: usize = 120;

    fn draft(&self) -> Result<AdvisedDraft, PurchaseInError> {
        for lines in [&self.speaks_for, &self.speaks_against, &self.to_ask] {
            if lines.len() > Self::MOST_LINES {
                return Err(PurchaseInError::ManyLines {
                    listing: self.listing,
                    given: lines.len(),
                });
            }

            let long = lines.iter().find(|line| line.chars().count() > Self::LONGEST_LINE);
            if let Some(line) = long {
                return Err(PurchaseInError::LongLine(line.clone()));
            }
        }

        Ok(AdvisedDraft {
            listing: ListingNumber::new(self.listing),
            name: self.name.clone(),
            speaks_for: self.speaks_for.clone(),
            speaks_against: self.speaks_against.clone(),
            to_ask: self.to_ask.clone(),
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdviseIn {
    words: String,
    lead: Option<AdvisedIn>,
    runner_up: Option<AdvisedIn>,
    nearest: Option<AdvisedIn>,
    ask_first: Option<AdvisedIn>,
}

impl AdviseIn {
    pub fn schema() -> Json {
        let advised = |description: &str| {
            json!({
                "type": "object",
                "description": description,
                "properties": {
                    "listing": { "type": "integer", "description": "The offer's number." },
                    "name": { "type": "string", "description": "What it is, in two to five words, as they would tell it apart: no price, no place." },
                    "speaks_for": { "type": "array", "items": { "type": "string" }, "description": "Why it is the one, for them, in their language: up to four lines, a reason each, the weightiest first, none past 120 characters. Its price, score and yearly cost are shown beside them." },
                    "speaks_against": { "type": "array", "items": { "type": "string" }, "description": "What they give up with it, in the same way: a line each, four at most." },
                    "to_ask": { "type": "array", "items": { "type": "string" }, "description": "What to ask its seller or see for themselves before paying, a line each, four at most, what decides it first. All that is open or in doubt of it belongs here." }
                },
                "required": ["listing", "name", "speaks_for"],
                "additionalProperties": false
            })
        };

        json!({
            "type": "object",
            "properties": {
                "words": { "type": "string", "description": "The decision and what it rests on, in their language, three sentences at most: what to take and why it and not the next, or why nothing yet and what would change that. No other offers in it, unless they asked after one." },
                "lead": advised("The offer the ranking leads with, when it clears the bar."),
                "runner_up": advised("The one after it, when it clears the bar too and there is none to ask about first."),
                "nearest": advised("Only when nothing clears the bar: the offer that comes nearest."),
                "ask_first": advised("The first that rank_offers says would lead, were its seller to say well of what its ad leaves out: speaks_for says what they gain with it, to_ask what has to be answered well.")
            },
            "required": ["words"],
            "additionalProperties": false
        })
    }

    pub fn draft(&self) -> Result<AdviceDraft, PurchaseInError> {
        Ok(AdviceDraft {
            words: self.words.clone(),
            lead: self.lead.as_ref().map(AdvisedIn::draft).transpose()?,
            runner_up: self.runner_up.as_ref().map(AdvisedIn::draft).transpose()?,
            nearest: self.nearest.as_ref().map(AdvisedIn::draft).transpose()?,
            ask_first: self.ask_first.as_ref().map(AdvisedIn::draft).transpose()?,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CorrectionIn {
    variable: String,
    says: String,
    value: ValueIn,
}

// what the checker answers with
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckedIn {
    corrections: Vec<CorrectionIn>,
    doubts: Vec<String>,
}

impl CheckedIn {
    pub fn schema() -> Json {
        json!({
            "type": "object",
            "properties": {
                "corrections": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "variable": { "type": "string", "description": "The name it is judged by, exactly." },
                            "says": { "type": "string", "description": "The ad's own words that settle it, copied." },
                            "value": ValueIn::schema()
                        },
                        "required": ["variable", "says", "value"],
                        "additionalProperties": false
                    }
                },
                "doubts": { "type": "array", "items": { "type": "string" } }
            },
            "required": ["corrections", "doubts"],
            "additionalProperties": false
        })
    }

    pub fn checked(&self) -> Checked {
        let corrections = self.corrections.iter().map(|correction| {
            Correction::new(
                Variable::new(&correction.variable),
                correction.value.value(),
                &correction.says,
            )
        });
        let doubts = self.doubts.iter().map(|doubt| doubt.trim().to_owned());

        Checked::new(
            corrections.collect(),
            doubts.filter(|doubt| !doubt.is_empty()).collect(),
        )
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OmissionIn {
    words: String,
    why: String,
    variable: String,
}

// what the critic answers with
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OmissionsIn {
    omissions: Vec<OmissionIn>,
}

impl OmissionsIn {
    pub fn schema() -> Json {
        json!({
            "type": "object",
            "properties": {
                "omissions": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "words": { "type": "string", "description": "Their own words that ask for it, copied." },
                            "why": { "type": "string", "description": "What they could regret without it, in their language." },
                            "variable": { "type": "string", "description": "What would measure it: \"noise_db\"." }
                        },
                        "required": ["words", "why", "variable"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["omissions"],
            "additionalProperties": false
        })
    }

    pub fn omissions(&self) -> Vec<Omission> {
        let omissions = self.omissions.iter();

        omissions
            .map(|omission| {
                Omission::new(
                    &omission.words,
                    Variable::new(&omission.variable),
                    &omission.why,
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn criteria_are_read_as_an_agent_writes_them_or_say_what_is_missing() {
        let written = r#"{
            "currency": "aed",
            "limits": [
                { "condition": { "variable": "Width cm", "at_least": 180, "at_most": 220.5 }, "why": "the wall" },
                { "condition": { "variable": "torn", "none_of": [true] }, "why": "to be sat on" }
            ],
            "wishes": [
                { "concern": "cost", "variable": "price", "weight": 40, "nothing": 3000, "full": 1000, "name": "price", "why": "to spend less" },
                { "concern": "fit", "variable": "fabric", "weight": 20, "grades": [{ "value": "linen", "score": 100 }, { "value": 2, "score": 10 }], "name": "fabric", "why": "it breathes" }
            ],
            "alike": ["kind"],
            "price_drivers": [{ "variable": "age", "in_a_year": 1 }],
            "yearly_costs": [{ "variable": "cleaning_a_year", "rises": 10 }],
            "held_years": 2.5,
            "set_aside": [{ "variable": "noise_db", "why": "nobody measures it" }]
        }"#;
        let criteria = serde_json::from_str::<SetCriteriaIn>(written).unwrap().criteria().unwrap();
        assert_eq!(
            criteria.words(),
            "Limits, in AED:\n- width_cm at least 180 (the wall)\n- width_cm at most 220.5 (the wall)\n- torn not yes \
             (to be sat on)\nWishes:\n- price weighs 40 for cost: nothing at 3000, all at 1000 (to spend \
             less)\n- fabric weighs 20 for fit: linen 100, 2 10 (it breathes)\nTogether: harm 0%, failure 0%, fit 33%, \
             cost 67%, parting 0%, past 0%.\nA year with it costs: what it \
             loses + cleaning_a_year (rises 10% a year of use).\nSet aside:\n- noise_db (nobody measures it)\nIt is good enough from 70 of 100, \
             and is kept for 2.5 years."
        );

        let unscaled = written.replace(r#""nothing": 3000, "#, "");
        let unasked = written.replace(r#", "none_of": [true]"#, "");
        let unconcerned = written.replace(r#""concern": "fit""#, r#""concern": "looks""#);
        let refused = [unscaled, unasked, unconcerned].map(|written| {
            let read = serde_json::from_str::<SetCriteriaIn>(&written).unwrap().criteria();
            read.unwrap_err().to_string()
        });
        assert_eq!(
            refused,
            [
                "\"price\" has no scale: give nothing and full, the figures it is worth nothing and all at, or grades \
                 for its values",
                "nothing is asked of \"torn\": give at_least, at_most, one_of or none_of, and more than one of them if \
                 all must hold",
                "\"looks\" is no concern: they are harm, failure, fit, cost, parting and past"
            ]
        );
    }
}
