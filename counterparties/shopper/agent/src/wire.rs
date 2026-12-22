use order_content::terms::{ContentError, SegmentIn, TermsIn};
use serde::Deserialize;
use serde_json::{Value, json};
use shopper_domain::answer::Reaction;
use shopper_domain::candidate::CandidateNumber;
use shopper_domain::errand::ErrandId;
use shopper_domain::goal::{
    GoalChange, InquiryNumber, NewInquiry, NewWant, Terms, WantChange, WantNumber,
};
use shopper_domain::market::Segment;
use shopper_domain::needs::{Need, Weight};
use shopper_domain::watch::Watch;
use time::Duration;
use uuid::Uuid;

// each call's input beside the schema the model writes it by
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartErrandIn {
    title: String,
    #[serde(default)]
    brief: String,
    #[serde(default)]
    wants: Vec<WantIn>,
    #[serde(default)]
    look_up: Vec<InquiryIn>,
    #[serde(default)]
    needs: Vec<NeedIn>,
    #[serde(default)]
    notes: String,
}

impl StartErrandIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "title": title_schema(),
                "brief": { "type": "string", "description": BRIEF },
                "wants": { "type": "array", "items": WantIn::schema(), "description": WANTS },
                "look_up": { "type": "array", "items": InquiryIn::schema(), "description": LOOK_UP },
                "needs": NeedIn::list_schema(),
                "notes": notes_schema()
            },
            "required": ["title", "wants", "look_up", "needs"],
            "additionalProperties": false
        })
    }

    pub fn title(&self) -> &str {
        self.title.trim()
    }

    pub fn brief(&self) -> &str {
        self.brief.trim()
    }

    pub fn wants(&self) -> Result<Vec<NewWant>, ContentError> {
        self.wants.iter().map(WantIn::want).collect()
    }

    pub fn look_up(&self) -> Vec<NewInquiry> {
        self.look_up.iter().map(InquiryIn::inquiry).collect()
    }

    pub fn needs(&self) -> Vec<Need> {
        self.needs.iter().map(NeedIn::need).collect()
    }

    pub fn notes(&self) -> &str {
        self.notes.trim()
    }
}

const BRIEF: &str = "When they named no thing and choosing well takes knowing the field, what matters to them, for \
                     research to find out which things would do: who it is for, how it is used, what they fear, what \
                     they can spend. Research reads owners, tests and the market first, and then searches for what it \
                     chose. Leave it out when they named the thing.";

const WANTS: &str = "The things any one of which would do, usually one. Each is searched for by its own name, so two \
                     models to choose between are two wants. None when they only ask a question, or give a brief.";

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
    needs: Option<Vec<NeedIn>>,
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
                        "properties": {
                            "number": number,
                            "name": name_schema(),
                            "terms": TermsIn::schema(),
                            "segment": SegmentIn::schema()
                        },
                        "required": ["number"],
                        "additionalProperties": false
                    },
                    "description": "Wants to look for otherwise, or to price against another market. Terms and \
                                    segments are replaced whole, so give all of them."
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
                "needs": NeedIn::list_schema(),
                "notes": notes_schema()
            },
            "required": ["errand"],
            "additionalProperties": false
        })
    }

    pub fn id(&self) -> ErrandId {
        ErrandId::new(self.errand)
    }

    pub fn goal_change(&self) -> Result<GoalChange, ContentError> {
        let added = self.add.iter().map(WantIn::want).collect::<Result<Vec<_>, _>>()?;
        let changed = self
            .change
            .iter()
            .map(|change| {
                let terms = change.terms.as_ref().map(TermsIn::json).transpose()?;
                let segment = change.segment.as_ref().map(SegmentIn::json).transpose()?;

                Ok(WantChange {
                    number: WantNumber::new(change.number),
                    name: change.name.clone(),
                    terms: terms.as_deref().map(Terms::new),
                    segment: segment.as_deref().map(Segment::new),
                })
            })
            .collect::<Result<Vec<_>, ContentError>>()?;
        let needs = self.needs.as_ref().map(|needs| needs.iter().map(NeedIn::need));

        Ok(GoalChange {
            title: self.title.clone(),
            brief: None,
            added,
            changed,
            dropped: self.drop.iter().copied().map(WantNumber::new).collect(),
            inquiries_added: self.look_up.iter().map(InquiryIn::inquiry).collect(),
            inquiries_dropped: self.drop_look_up.iter().copied().map(InquiryNumber::new).collect(),
            needs: needs.map(Iterator::collect),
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
    segment: Option<SegmentIn>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WantIn {
    name: String,
    terms: TermsIn,
    segment: Option<SegmentIn>,
}

impl WantIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "name": name_schema(),
                "terms": TermsIn::schema(),
                "segment": { "anyOf": [SegmentIn::schema(), { "type": "null" }] }
            },
            "required": ["name", "terms", "segment"],
            "additionalProperties": false
        })
    }

    pub fn want(&self) -> Result<NewWant, ContentError> {
        let terms = Terms::new(&self.terms.json()?);
        let segment = self.segment.as_ref().map(SegmentIn::json).transpose()?;

        Ok(
            NewWant::new(self.name.trim(), terms)
                .with_segment(segment.as_deref().map(Segment::new)),
        )
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InquiryIn {
    about: String,
    questions: Vec<String>,
}

impl InquiryIn {
    pub fn schema() -> Value {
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

    pub fn inquiry(&self) -> NewInquiry {
        let questions = self.questions.iter().map(|question| question.trim().to_owned());

        NewInquiry::new(self.about.trim(), &questions.collect::<Vec<_>>())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NeedIn {
    what: String,
    weight: WeightIn,
    why: String,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum WeightIn {
    Safety,
    Must,
    Nice,
}

impl NeedIn {
    pub fn list_schema() -> Value {
        json!({
            "type": "array",
            "items": {
                "type": "object",
                "properties": {
                    "what": {
                        "type": "string",
                        "description": "What the thing has to do for them, a few words that are so or aren't of \
                                        each one found: \"safe for a baby in the back\", \"steady at 140 km/h\", \
                                        \"free of latex and BPA\", \"never crashed\"."
                    },
                    "weight": { "type": "string", "enum": ["safety", "must", "nice"] },
                    "why": {
                        "type": "string",
                        "description": "Why it matters to them, a few words: what they said, or what follows from \
                                        who they are and how they will use it: \"a baby rides in the back\", \
                                        \"a daily Dubai highway\", \"you said so\"."
                    }
                },
                "required": ["what", "weight", "why"],
                "additionalProperties": false
            },
            "description": "What they need of what they buy, by which every thing found is judged and scored: 3 to 8 \
                            of them, or none when they only ask a question, the weightiest first, in the person's \
                            language. Think of their life as well as their words: a family, a climate, the roads, \
                            the use. `safety` is what could hurt someone, and a thing that fails one is never \
                            advised; `must` is what makes it useless if it fails; `nice` is the rest. They see this \
                            list. Given anew, it replaces the whole list."
        })
    }

    pub fn need(&self) -> Need {
        let weight = match self.weight {
            WeightIn::Safety => Weight::Safety,
            WeightIn::Must => Weight::Must,
            WeightIn::Nice => Weight::Nice,
        };

        Need::new(&self.what, weight, &self.why)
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarketIn {
    errand: Uuid,
    want: u32,
    from: Option<u64>,
    to: Option<u64>,
    page: Option<usize>,
}

impl MarketIn {
    pub fn schema() -> Value {
        let amount = |description: &str| json!({ "type": "integer", "description": description });

        json!({
            "type": "object",
            "properties": {
                "errand": errand_schema(),
                "want": { "type": "integer", "description": "The number of the want whose market to read." },
                "from": amount("The lowest price to read, in whole units of the market's currency."),
                "to": amount("The highest price to read, in whole units of the market's currency."),
                "page": { "type": "integer", "description": "The page of those lines, from 1, which is the first when left out." }
            },
            "required": ["errand", "want"],
            "additionalProperties": false
        })
    }

    pub fn id(&self) -> ErrandId {
        ErrandId::new(self.errand)
    }

    pub fn want(&self) -> WantNumber {
        WantNumber::new(self.want)
    }

    pub fn from(&self) -> Option<u64> {
        self.from
    }

    pub fn to(&self) -> Option<u64> {
        self.to
    }

    pub fn page(&self) -> usize {
        self.page.unwrap_or(1).max(1)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListingIn {
    errand: Uuid,
    want: u32,
    source: String,
    number: u32,
}

impl ListingIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "errand": errand_schema(),
                "want": { "type": "integer", "description": "The number of the want whose market it is in." },
                "source": { "type": "string", "description": "Whose market it is, as read_market names it." },
                "number": { "type": "integer", "description": "Its number in that market, the second on its line." }
            },
            "required": ["errand", "want", "source", "number"],
            "additionalProperties": false
        })
    }

    pub fn id(&self) -> ErrandId {
        ErrandId::new(self.errand)
    }

    pub fn want(&self) -> WantNumber {
        WantNumber::new(self.want)
    }

    pub fn source(&self) -> &str {
        self.source.trim()
    }

    pub fn number(&self) -> u32 {
        self.number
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

pub fn notes_schema() -> Value {
    json!({
        "type": "string",
        "description": "What else matters to this person, in plain words, for whoever chooses among the things found: \
                        who it is for, what they like and dislike, and why. Websites never see it. Don't repeat the \
                        terms or the needs in it. Given anew, it replaces the whole of it."
    })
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
