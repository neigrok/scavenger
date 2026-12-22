use order_content::terms::{SegmentIn, TermsIn};
use serde::Deserialize;
use serde_json::{Value, json};
use shopper_domain::answer::Reaction;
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
    segment: Option<SegmentIn>,
}

impl SearchListingsIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "name": { "type": "string", "description": "What this search is for, in a few words, as they would say it: \"Toyota Camry 2019-2022\"." },
                "terms": TermsIn::schema(),
                "segment": { "anyOf": [SegmentIn::schema(), { "type": "null" }], "description": "The market segment when such things are sold by many or second hand; its market is read beside the search." }
            },
            "required": ["name", "terms", "segment"],
            "additionalProperties": false
        })
    }

    pub fn name(&self) -> &str {
        self.name.trim()
    }

    pub fn terms_json(&self) -> Result<String, order_content::terms::ContentError> {
        self.terms.json()
    }

    pub fn segment_json(&self) -> Result<Option<String>, order_content::terms::ContentError> {
        self.segment.as_ref().map(SegmentIn::json).transpose()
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
pub struct ReadListingsIn {
    page: Option<usize>,
}

impl ReadListingsIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "page": { "type": "integer", "description": "The page of listings, from 1, twenty at a time." }
            },
            "additionalProperties": false
        })
    }

    pub fn page(&self) -> usize {
        self.page.unwrap_or(1).max(1)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadListingIn {
    number: u32,
}

impl ReadListingIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "number": { "type": "integer", "description": "The listing's number in this task." }
            },
            "required": ["number"],
            "additionalProperties": false
        })
    }

    pub fn number(&self) -> shopper_domain::listing::ListingNumber {
        shopper_domain::listing::ListingNumber::new(self.number)
    }

    pub fn raw_number(&self) -> u32 {
        self.number
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadMarketIn {
    segment: SegmentIn,
}

impl ReadMarketIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "segment": SegmentIn::schema()
            },
            "required": ["segment"],
            "additionalProperties": false
        })
    }

    pub fn segment_json(&self) -> Result<String, order_content::terms::ContentError> {
        self.segment.json()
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
                "words": { "type": "string", "description": "What you found to tell the chat agent: the answer, or what was found and why nothing would do, or a question only the person can answer." }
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
}

impl StartTaskIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "title": { "type": "string", "description": "What they are after, in two to six words: \"A family car under 80k AED\"." },
                "brief": { "type": "string", "description": "What is wanted and all that bears on it, nothing else: what they said, who it is for, how it is used, their budget and needs." }
            },
            "required": ["title", "brief"],
            "additionalProperties": false
        })
    }

    pub fn title(&self) -> &str {
        self.title.trim()
    }

    pub fn brief(&self) -> &str {
        self.brief.trim()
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
pub struct ReportPicksIn {
    needs: Vec<NeedPickIn>,
    advice: String,
    picks: Vec<PickIn>,
    #[serde(default)]
    warnings: Vec<WarningIn>,
    #[serde(default)]
    passed_over: Vec<PassedOverIn>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NeedPickIn {
    what: String,
    weight: String,
    #[serde(default)]
    why: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PickIn {
    listing: u32,
    name: String,
    price: Option<String>,
    market: Option<String>,
    speaks_for: String,
    speaks_against: Option<String>,
    #[serde(default)]
    judged: Vec<JudgedIn>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct JudgedIn {
    need: String,
    meets: String,
    why: String,
    source_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WarningIn {
    text: String,
    source_url: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PassedOverIn {
    why: String,
    listings: Vec<u32>,
}

impl ReportPicksIn {
    pub fn schema() -> Value {
        let need = json!({"what": {"type": "string"}, "weight": {"type": "string", "enum": ["safety", "must", "nice"]}, "why": {"type": "string"}});
        let judged = json!({"need": {"type": "string"}, "meets": {"type": "string", "enum": ["yes", "partly", "no", "unknown"]}, "why": {"type": "string"}, "source_url": {"anyOf": [{"type": "string"}, {"type": "null"}]}});
        json!({
            "type": "object",
            "properties": {
                "needs": {"type": "array", "items": {"type": "object", "properties": need, "required": ["what", "weight", "why"], "additionalProperties": false}, "description": "Every need the brief names, the weightiest first."},
                "advice": {"type": "string", "description": "A line of advice on choosing among the picks."},
                "picks": {"type": "array", "items": {"type": "object", "properties": {
                    "listing": {"type": "integer"},
                    "name": {"type": "string"},
                    "price": {"anyOf": [{"type": "string"}, {"type": "null"}]},
                    "market": {"anyOf": [{"type": "string"}, {"type": "null"}]},
                    "speaks_for": {"type": "string"},
                    "speaks_against": {"anyOf": [{"type": "string"}, {"type": "null"}]},
                    "judged": {"type": "array", "items": {"type": "object", "properties": judged, "required": ["need", "meets", "why"], "additionalProperties": false}}
                }, "required": ["listing", "name", "price", "market", "speaks_for", "speaks_against", "judged"], "additionalProperties": false}, "description": "At most five listings, each judged on every need; a need left out is unknown, and the score is worked out by the shopper."},
                "warnings": {"type": "array", "items": {"type": "object", "properties": {"text": {"type": "string"}, "source_url": {"type": "string"}}, "required": ["text", "source_url"], "additionalProperties": false}, "description": "What a buyer must know before paying, each with an address the task read."},
                "passed_over": {"type": "array", "items": {"type": "object", "properties": {"why": {"type": "string"}, "listings": {"type": "array", "items": {"type": "integer"}}}, "required": ["why", "listings"], "additionalProperties": false}}
            },
            "required": ["needs", "advice", "picks"],
            "additionalProperties": false
        })
    }

    pub fn proposal(&self) -> Result<shopper_domain::task_picks::PicksProposal, String> {
        let needs = self
            .needs
            .iter()
            .map(|n| {
                let weight = match n.weight.as_str() {
                    "safety" => shopper_domain::needs::Weight::Safety,
                    "must" => shopper_domain::needs::Weight::Must,
                    "nice" => shopper_domain::needs::Weight::Nice,
                    other => return Err(format!("{other:?} is no weight of a need")),
                };
                Ok(shopper_domain::needs::Need::new(&n.what, weight, &n.why))
            })
            .collect::<Result<Vec<_>, String>>()?;
        let picks = self
            .picks
            .iter()
            .map(|p| {
                let judged = p
                    .judged
                    .iter()
                    .map(|j| {
                        let meets = match j.meets.as_str() {
                            "yes" => shopper_domain::needs::Meets::Yes,
                            "partly" => shopper_domain::needs::Meets::Partly,
                            "no" => shopper_domain::needs::Meets::No,
                            "unknown" => shopper_domain::needs::Meets::Unknown,
                            other => return Err(format!("{other:?} is no verdict")),
                        };
                        Ok(shopper_domain::task_picks::JudgedDraft {
                            need: j.need.clone(),
                            meets,
                            why: j.why.clone(),
                            source_url: j.source_url.clone(),
                        })
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                Ok(shopper_domain::task_picks::PickDraft {
                    listing: shopper_domain::listing::ListingNumber::new(p.listing),
                    name: p.name.clone(),
                    price: p.price.clone(),
                    market: p.market.clone(),
                    speaks_for: p.speaks_for.clone(),
                    speaks_against: p.speaks_against.clone(),
                    judged,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let warnings = self
            .warnings
            .iter()
            .map(|w| shopper_domain::task_picks::WarningDraft {
                text: w.text.clone(),
                source_url: w.source_url.clone(),
            })
            .collect();
        let passed_over = self
            .passed_over
            .iter()
            .map(|p| {
                (
                    p.why.clone(),
                    p.listings
                        .iter()
                        .map(|n| shopper_domain::listing::ListingNumber::new(*n))
                        .collect(),
                )
            })
            .collect();
        Ok(shopper_domain::task_picks::PicksProposal {
            needs,
            advice: self.advice.trim().to_owned(),
            picks,
            warnings,
            passed_over,
        })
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
                "watch": {"type": "boolean", "description": "True to watch it on a schedule and tell them of new ones that beat its picks, false to stop."},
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
