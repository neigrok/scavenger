use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use shopper_domain::candidate::CandidateNumber;
use shopper_domain::errand::ErrandId;
use shopper_domain::goal::{
    Check, GoalChange, InquiryNumber, NewInquiry, NewWant, Terms, WantChange, WantNumber, Weight,
};
use shopper_domain::watch::Watch;
use time::Duration;
use uuid::Uuid;

// each call's input beside the schema the model writes it by
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartErrandIn {
    title: String,
    #[serde(default)]
    wants: Vec<WantIn>,
    #[serde(default)]
    look_up: Vec<InquiryIn>,
    #[serde(default)]
    checks: Vec<CheckIn>,
    #[serde(default)]
    notes: String,
}

impl StartErrandIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "title": title_schema(),
                "wants": { "type": "array", "items": WantIn::schema(), "description": WANTS },
                "look_up": { "type": "array", "items": InquiryIn::schema(), "description": LOOK_UP },
                "checks": CheckIn::list_schema(),
                "notes": notes_schema()
            },
            "required": ["title", "wants", "look_up", "checks"],
            "additionalProperties": false
        })
    }

    pub fn title(&self) -> &str {
        self.title.trim()
    }

    pub fn wants(&self) -> Result<Vec<NewWant>, serde_json::Error> {
        self.wants.iter().map(WantIn::want).collect()
    }

    pub fn look_up(&self) -> Vec<NewInquiry> {
        self.look_up.iter().map(InquiryIn::inquiry).collect()
    }

    pub fn checks(&self) -> Vec<Check> {
        self.checks.iter().map(CheckIn::check).collect()
    }

    pub fn notes(&self) -> &str {
        self.notes.trim()
    }
}

const WANTS: &str = "The things any one of which would do, usually one. Each is searched for by its own name, so two \
                     models to choose between are two wants. None when they only ask a question.";

const LOOK_UP: &str = "What to find out on the web, from owners, tests and recall notices: one for each model they \
                       named, or one for the kind of thing when they named none, three at most. When they only ask \
                       which of several is better, one for all of them together, since only then are they compared.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangeErrandIn {
    errand: Uuid,
    title: Option<String>,
    #[serde(default)]
    add: Vec<WantIn>,
    #[serde(default)]
    change: Vec<WantChangeIn>,
    #[serde(default)]
    drop: Vec<u32>,
    #[serde(default)]
    look_up: Vec<InquiryIn>,
    #[serde(default)]
    drop_look_up: Vec<u32>,
    checks: Option<Vec<CheckIn>>,
    notes: Option<String>,
}

impl ChangeErrandIn {
    pub fn schema() -> Value {
        let number =
            json!({ "type": "integer", "description": "The want's number in its errand." });

        json!({
            "type": "object",
            "properties": {
                "errand": errand_schema(),
                "title": title_schema(),
                "add": {
                    "type": "array",
                    "items": WantIn::schema(),
                    "description": "More things that would do just as well."
                },
                "change": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": { "number": number, "name": name_schema(), "terms": TermsIn::schema() },
                        "required": ["number"],
                        "additionalProperties": false
                    },
                    "description": "Wants to look for otherwise. Terms are replaced whole, so give all of them."
                },
                "drop": {
                    "type": "array",
                    "items": { "type": "integer" },
                    "description": "The numbers of wants that no longer would do."
                },
                "look_up": {
                    "type": "array",
                    "items": InquiryIn::schema(),
                    "description": "More to find out on the web, as for a model just added. What was found out before \
                                    stays, so don't ask it again."
                },
                "drop_look_up": {
                    "type": "array",
                    "items": { "type": "integer" },
                    "description": "The numbers of what no longer has to be known, as of a model just dropped."
                },
                "checks": CheckIn::list_schema(),
                "notes": notes_schema()
            },
            "required": ["errand"],
            "additionalProperties": false
        })
    }

    pub fn id(&self) -> ErrandId {
        ErrandId::new(self.errand)
    }

    pub fn goal_change(&self) -> Result<GoalChange, serde_json::Error> {
        let added = self.add.iter().map(WantIn::want).collect::<Result<Vec<_>, _>>()?;
        let changed = self
            .change
            .iter()
            .map(|change| {
                let terms = change.terms.as_ref().map(TermsIn::terms).transpose()?;

                Ok(WantChange {
                    number: WantNumber::new(change.number),
                    name: change.name.clone(),
                    terms,
                })
            })
            .collect::<Result<Vec<_>, serde_json::Error>>()?;
        let checks = self.checks.as_ref().map(|checks| checks.iter().map(CheckIn::check));

        Ok(GoalChange {
            title: self.title.clone(),
            added,
            changed,
            dropped: self.drop.iter().copied().map(WantNumber::new).collect(),
            inquiries_added: self.look_up.iter().map(InquiryIn::inquiry).collect(),
            inquiries_dropped: self.drop_look_up.iter().copied().map(InquiryNumber::new).collect(),
            checks: checks.map(Iterator::collect),
            notes: self.notes.clone(),
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WantChangeIn {
    number: u32,
    name: Option<String>,
    terms: Option<TermsIn>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WantIn {
    name: String,
    terms: TermsIn,
}

impl WantIn {
    fn schema() -> Value {
        json!({
            "type": "object",
            "properties": { "name": name_schema(), "terms": TermsIn::schema() },
            "required": ["name", "terms"],
            "additionalProperties": false
        })
    }

    fn want(&self) -> Result<NewWant, serde_json::Error> {
        Ok(NewWant::new(self.name.trim(), self.terms.terms()?))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InquiryIn {
    about: String,
    questions: Vec<String>,
}

impl InquiryIn {
    fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "about": {
                    "type": "string",
                    "description": "The model with its maker, or the kind of thing, as it would be searched for: \
                                    \"Stokke Yoyo 3 stroller\", \"pacifier for a newborn\", \"Philips Avent Soothie or \
                                    MAM Start pacifier\"."
                },
                "questions": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "What to find out, 2 to 4 questions, short, in the person's language, since they \
                                    read them with the answers. If they asked something, theirs comes first. Then what \
                                    matters of: what owners complain of, which years or versions are \
                                    better avoided, whether it was recalled or found unsafe, how a fake is told, and \
                                    for a kind of thing, which ones do best in tests."
                }
            },
            "required": ["about", "questions"],
            "additionalProperties": false
        })
    }

    fn inquiry(&self) -> NewInquiry {
        let questions = self.questions.iter().map(|question| question.trim().to_owned());

        NewInquiry::new(self.about.trim(), &questions.collect::<Vec<_>>())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckIn {
    what: String,
    weight: WeightIn,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum WeightIn {
    Safety,
    Must,
    Nice,
}

impl CheckIn {
    fn list_schema() -> Value {
        json!({
            "type": "array",
            "items": {
                "type": "object",
                "properties": {
                    "what": { "type": "string" },
                    "weight": { "type": "string", "enum": ["safety", "must", "nice"] }
                },
                "required": ["what", "weight"],
                "additionalProperties": false
            },
            "description": "What a careful buyer who knows the subject would verify of each thing found, 2 to 6 of \
                            them, or none when they only ask a question, the weightiest first, a few words each, in the person's language. Each is so or \
                            isn't: \"free of latex and BPA\", \"GCC specs, not an import\", \"accident-free\". They \
                            see this list. `safety` is what could hurt someone, `must` is what makes it useless if \
                            it fails, `nice` is the rest. Given anew, it replaces the whole list."
        })
    }

    fn check(&self) -> Check {
        let weight = match self.weight {
            WeightIn::Safety => Weight::Safety,
            WeightIn::Must => Weight::Must,
            WeightIn::Nice => Weight::Nice,
        };

        Check::new(self.what.trim(), weight)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ErrandIn {
    errand: Uuid,
}

impl ErrandIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": { "errand": errand_schema() },
            "required": ["errand"],
            "additionalProperties": false
        })
    }

    pub fn id(&self) -> ErrandId {
        ErrandId::new(self.errand)
    }
}

#[derive(Debug, thiserror::Error)]
#[error("a watch lasts 1 to {most} days, not {0}", most = Watch::LONGEST.whole_days())]
pub struct WatchDaysError(i64);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WatchErrandIn {
    errand: Uuid,
    watch: bool,
    days: Option<i64>,
}

impl WatchErrandIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "errand": errand_schema(),
                "watch": {
                    "type": "boolean",
                    "description": "True to watch it, false to stop watching it."
                },
                "days": {
                    "type": "integer",
                    "description": format!(
                        "How many days to watch it from now, {} at most; {} when left out.",
                        Watch::LONGEST.whole_days(),
                        Watch::USUAL.whole_days()
                    )
                }
            },
            "required": ["errand", "watch"],
            "additionalProperties": false
        })
    }

    pub fn id(&self) -> ErrandId {
        ErrandId::new(self.errand)
    }

    // how long from now, or none to stop watching
    pub fn watch_for(&self) -> Result<Option<Duration>, WatchDaysError> {
        if !self.watch {
            return Ok(None);
        }

        let Some(days) = self.days else {
            return Ok(Some(Watch::USUAL));
        };
        let watch_for = Duration::days(days);
        if days < 1 || watch_for > Watch::LONGEST {
            return Err(WatchDaysError(days));
        }

        Ok(Some(watch_for))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CandidatesIn {
    errand: Uuid,
    numbers: Vec<u32>,
}

impl CandidatesIn {
    pub fn schema(most: usize) -> Value {
        json!({
            "type": "object",
            "properties": {
                "errand": errand_schema(),
                "numbers": {
                    "type": "array",
                    "items": { "type": "integer" },
                    "description": format!("The numbers of the things in that errand, {most} at most.")
                }
            },
            "required": ["errand", "numbers"],
            "additionalProperties": false
        })
    }

    pub fn id(&self) -> ErrandId {
        ErrandId::new(self.errand)
    }

    pub fn numbers(&self) -> Vec<CandidateNumber> {
        self.numbers.iter().copied().map(CandidateNumber::new).collect()
    }
}

fn errand_schema() -> Value {
    json!({ "type": "string", "description": "The errand's id, as it was given to you." })
}

fn title_schema() -> Value {
    json!({
        "type": "string",
        "description": "What they are after, in two to six words of their own language, as the heading they will see: \
                        \"Toyota FJ Cruiser under 100k\"."
    })
}

fn name_schema() -> Value {
    json!({
        "type": "string",
        "description": "What people call this thing, in a word or three, as they will see it: \"Yoyo 3\"."
    })
}

fn notes_schema() -> Value {
    json!({
        "type": "string",
        "description": "What else matters to this person, in plain words, for whoever chooses among the things found: \
                        who it is for, what they like and dislike, and why. Websites never see it. Don't repeat the \
                        terms or the checks in it. Given anew, it replaces the whole of it."
    })
}

// an order's content as docs/order-content.md has it; written again from here, the same terms are the same text
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TermsIn {
    want: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    location: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    budget: Option<BudgetIn>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    constraints: Vec<ConstraintIn>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    extra: Map<String, Value>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BudgetIn {
    amount: String,
    currency: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ConstraintIn {
    key: String,
    op: OpIn,
    value: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    hard: Option<bool>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OpIn {
    Eq,
    In,
    Gte,
    Lte,
    Between,
    Contains,
    Near,
}

impl TermsIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "description": "What the finders look for: an order's content, as the reference describes it.",
            "properties": {
                "want": { "type": "string" },
                "category": { "type": "string" },
                "location": { "type": "string" },
                "budget": {
                    "type": "object",
                    "properties": {
                        "amount": { "type": "string" },
                        "currency": { "type": "string" }
                    },
                    "required": ["amount", "currency"],
                    "additionalProperties": false
                },
                "constraints": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "key": { "type": "string" },
                            "op": { "enum": ["eq", "in", "gte", "lte", "between", "contains", "near"] },
                            "value": {},
                            "hard": { "type": "boolean" }
                        },
                        "required": ["key", "op", "value"],
                        "additionalProperties": false
                    }
                },
                "extra": { "type": "object" }
            },
            "required": ["want"],
            "additionalProperties": false
        })
    }

    pub fn terms(&self) -> Result<Terms, serde_json::Error> {
        let json = serde_json::to_string(self)?;

        Ok(Terms::new(&json))
    }
}
