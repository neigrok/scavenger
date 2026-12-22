use order_content::terms::TermsIn;
use serde::Deserialize;
use serde_json::{Value, json};
use shopper_actions::tasks::start_task::Aim;
use shopper_domain::answer::Reaction;
use shopper_domain::task::TaskId;
use shopper_domain::watch::WatchCadence;

#[derive(Debug, thiserror::Error)]
#[error("{0} is no reaction of yours: react with one of {emoji}", emoji = ReactIn::emoji().join(" "))]
pub struct ReactionError(String);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReactIn {
    emoji: String,
}

impl ReactIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": { "emoji": { "type": "string", "enum": Self::emoji() } },
            "required": ["emoji"],
            "additionalProperties": false
        })
    }

    fn emoji() -> [&'static str; 9] {
        Reaction::answering().map(Reaction::emoji)
    }

    pub fn reaction(&self) -> Result<Reaction, ReactionError> {
        let reaction =
            Reaction::answering().into_iter().find(|reaction| reaction.emoji() == self.emoji);

        reaction.ok_or_else(|| ReactionError(self.emoji.clone()))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RememberIn {
    fact: String,
}

impl RememberIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "fact": {
                    "type": "string",
                    "description": "One thing about the person that will matter again, a line in their language: \
                                    \"a family with a small child\", \"lives in Dubai\". What they said, or what \
                                    follows from it, never a guess."
                }
            },
            "required": ["fact"],
            "additionalProperties": false
        })
    }

    pub fn fact(&self) -> &str {
        self.fact.trim()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForgetIn {
    fact: String,
}

impl ForgetIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "fact": {
                    "type": "string",
                    "description": "The fact to forget, as it was noted."
                }
            },
            "required": ["fact"],
            "additionalProperties": false
        })
    }

    pub fn fact(&self) -> &str {
        self.fact.trim()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkillIn {
    name: String,
}

impl SkillIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "name": {
                    "type": "string",
                    "description": "The skill's name, as it was listed."
                }
            },
            "required": ["name"],
            "additionalProperties": false
        })
    }

    pub fn name(&self) -> &str {
        self.name.trim()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchListingsIn {
    name: String,
    terms: TermsIn,
}

impl SearchListingsIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "name": { "type": "string", "description": "What this search is for, in a few words, as they would say it: \"Toyota Camry 2019-2022\"." },
                "terms": TermsIn::schema()
            },
            "required": ["name", "terms"],
            "additionalProperties": false
        })
    }

    pub fn name(&self) -> &str {
        self.name.trim()
    }

    pub fn terms_json(&self) -> Result<String, order_content::terms::ContentError> {
        self.terms.json()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AskAroundIn {
    about: String,
    questions: Vec<String>,
}

impl AskAroundIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "about": { "type": "string", "description": "The model with its maker, or the kind of thing." },
                "questions": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "What to find out, two to four questions, in the person's language."
                }
            },
            "required": ["about", "questions"],
            "additionalProperties": false
        })
    }

    pub fn about(&self) -> &str {
        self.about.trim()
    }

    pub fn questions(&self) -> Vec<String> {
        self.questions.iter().map(|question| question.trim().to_owned()).collect()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadReportsIn {
    about: String,
}

impl ReadReportsIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "about": { "type": "string", "description": "What you asked around about, as you wrote it then." }
            },
            "required": ["about"],
            "additionalProperties": false
        })
    }

    pub fn about(&self) -> &str {
        self.about.trim()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadOfferIn {
    number: u32,
}

impl ReadOfferIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "number": { "type": "integer", "description": "The offer's number in this task." }
            },
            "required": ["number"],
            "additionalProperties": false
        })
    }

    pub fn number(&self) -> shopper_domain::listing::ListingNumber {
        shopper_domain::listing::ListingNumber::new(self.number)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanIn {
    steps: Vec<PlanStepIn>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlanStepIn {
    text: String,
    mark: String,
}

impl PlanIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "steps": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "text": { "type": "string" },
                            "mark": { "type": "string", "enum": ["todo", "doing", "done"] }
                        },
                        "required": ["text", "mark"],
                        "additionalProperties": false
                    },
                    "description": "Your steps, in order, with their marks; replace the whole plan each time."
                }
            },
            "required": ["steps"],
            "additionalProperties": false
        })
    }

    pub fn plan(&self) -> Result<shopper_domain::task::Plan, String> {
        let steps = self
            .steps
            .iter()
            .map(|step| {
                let mark = shopper_domain::task::PlanMark::parse(&step.mark)
                    .ok_or_else(|| format!("{:?} is no mark of a plan step", step.mark))?;
                Ok(shopper_domain::task::PlanStep::new(&step.text, mark))
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(shopper_domain::task::Plan::new(steps))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportIn {
    words: String,
}

impl ReportIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "words": { "type": "string", "description": "What you found to tell the chat agent: the answer, or a question only the person can answer." }
            },
            "required": ["words"],
            "additionalProperties": false
        })
    }

    pub fn words(&self) -> &str {
        self.words.trim()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartTaskIn {
    title: String,
    brief: String,
    buys: bool,
    #[serde(default)]
    apart_from: Vec<uuid::Uuid>,
}

impl StartTaskIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "title": { "type": "string", "description": "What they are after, in two to six words: \"A family car under 80k AED\"." },
                "brief": { "type": "string", "description": "What is wanted and all that bears on it, nothing else: what they said, who it is for, how it is used, their budget and needs." },
                "buys": { "type": "boolean", "description": "True when it is to end in one thing to buy, false when it only finds something out." },
                "apart_from": { "type": "array", "items": { "type": "string" }, "description": "The ids of the tasks that are buying something for them already, when this is yet another thing." }
            },
            "required": ["title", "brief", "buys"],
            "additionalProperties": false
        })
    }

    pub fn title(&self) -> &str {
        self.title.trim()
    }

    pub fn brief(&self) -> &str {
        self.brief.trim()
    }

    pub fn aim(&self) -> Aim {
        match self.buys {
            true => Aim::Buy {
                apart_from: self.apart_from.iter().map(|id| TaskId::new(*id)).collect(),
            },
            false => Aim::FindOut,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TellTaskIn {
    task: uuid::Uuid,
    words: String,
}

impl TellTaskIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "task": { "type": "string", "description": "The task's id, as it was given to you." },
                "words": { "type": "string", "description": "What changed, or the question to ask the task." }
            },
            "required": ["task", "words"],
            "additionalProperties": false
        })
    }

    pub fn task(&self) -> shopper_domain::task::TaskId {
        shopper_domain::task::TaskId::new(self.task)
    }

    pub fn words(&self) -> &str {
        self.words.trim()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskIn {
    task: uuid::Uuid,
}

impl TaskIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "task": { "type": "string", "description": "The task's id, as it was given to you." }
            },
            "required": ["task"],
            "additionalProperties": false
        })
    }

    pub fn task(&self) -> shopper_domain::task::TaskId {
        shopper_domain::task::TaskId::new(self.task)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListTasksIn {
    include_ended: Option<bool>,
}

impl ListTasksIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "include_ended": { "type": "boolean", "description": "Include tasks that ended: reported, stopped or failed." }
            },
            "additionalProperties": false
        })
    }

    pub fn include_ended(&self) -> bool {
        self.include_ended.unwrap_or(false)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShowListingsIn {
    task: uuid::Uuid,
    numbers: Vec<u32>,
}

impl ShowListingsIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "task": {"type": "string", "description": "The task's id."},
                "numbers": {"type": "array", "items": {"type": "integer"}, "description": "The listings to show, at most five."}
            },
            "required": ["task", "numbers"],
            "additionalProperties": false
        })
    }
    pub fn task(&self) -> shopper_domain::task::TaskId {
        shopper_domain::task::TaskId::new(self.task)
    }
    pub fn numbers(&self) -> Vec<shopper_domain::listing::ListingNumber> {
        self.numbers.iter().map(|n| shopper_domain::listing::ListingNumber::new(*n)).collect()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WatchTaskIn {
    task: uuid::Uuid,
    watch: bool,
    days: Option<i64>,
    cadence: Option<String>,
}

impl WatchTaskIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "task": {"type": "string", "description": "The task's id."},
                "watch": {"type": "boolean", "description": "True to watch it on a schedule and tell them of one that beats what it advised, false to stop."},
                "days": {"type": "integer", "description": "Days to watch, 30 unless said, 90 at most."},
                "cadence": {
                    "type": "string",
                    "enum": ["hourly", "every_6_hours", "every_12_hours", "daily"],
                    "description": "How often to look: every_6_hours unless said. daily looks at 06:00 UTC."
                }
            },
            "required": ["task", "watch"],
            "additionalProperties": false
        })
    }
    pub fn task(&self) -> shopper_domain::task::TaskId {
        shopper_domain::task::TaskId::new(self.task)
    }
    pub fn watch(&self) -> bool {
        self.watch
    }
    pub fn days(&self) -> Option<i64> {
        self.days
    }
    pub fn cadence(&self) -> Result<Option<WatchCadence>, String> {
        let Some(cadence) = &self.cadence else {
            return Ok(None);
        };
        WatchCadence::parse(cadence)
            .map(Some)
            .ok_or_else(|| format!("there is no cadence called {cadence:?}"))
    }
}
