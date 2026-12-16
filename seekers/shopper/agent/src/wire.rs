use seeker::finders::Finder;
use seeker::orders::{Offer, OrderRead};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use serde_json::{Map, Value, json};
use shopper_actions::requests::request_status::Status;
use shopper_domain::judgment::Tally;
use shopper_domain::request::{LatestChange, Request, RequestState, Terms};
use time::OffsetDateTime;
use uuid::Uuid;

// each call's input beside the schema the model writes it by
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartRequestIn {
    pub terms: TermsIn,
    #[serde(default)]
    pub notes: String,
}

impl StartRequestIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": { "terms": TermsIn::schema(), "notes": notes_schema() },
            "required": ["terms"],
            "additionalProperties": false
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviseRequestIn {
    pub id: Uuid,
    pub terms: Option<TermsIn>,
    pub notes: Option<String>,
}

impl ReviseRequestIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": { "type": "string", "description": "The request's id, as it was given to you." },
                "terms": TermsIn::schema(),
                "notes": notes_schema()
            },
            "required": ["id"],
            "additionalProperties": false
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestIdIn {
    pub id: Uuid,
}

impl RequestIdIn {
    pub fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": { "type": "string", "description": "The request's id, as it was given to you." }
            },
            "required": ["id"],
            "additionalProperties": false
        })
    }
}

fn notes_schema() -> Value {
    json!({
        "type": "string",
        "description": "The person's taste, in plain words, which finders never see: what they like and \
                        dislike, and why. Leave it empty until they say something of the kind, and never \
                        repeat the terms in it. When they write in another language than English, it starts by \
                        saying so, as in \"They write in Spanish.\": the words on their cards go by it."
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

#[derive(Serialize)]
pub struct FindersOut<'a> {
    pub finders: Vec<FinderOut<'a>>,
    pub total: u64,
}

#[derive(Serialize)]
pub struct FinderOut<'a> {
    id: &'a str,
    title: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<&'a str>,
}

impl<'a> From<&'a Finder> for FinderOut<'a> {
    fn from(finder: &'a Finder) -> Self {
        Self {
            id: finder.id().as_str(),
            title: finder.title(),
            description: finder.description(),
        }
    }
}

#[derive(Serialize)]
pub struct RequestOut<'a> {
    id: Uuid,
    state: &'static str,
    revision: u32,
    terms: &'a RawValue,
    notes: &'a str,
    latest_change: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    found: Option<String>,
}

impl RequestOut<'_> {
    // how the things found for it stand, in words, and only the counts there are
    pub fn with_found(self, tally: Tally) -> Self {
        let counts = [
            (tally.fit, "fit"),
            (tally.liked, "they pressed ✅ on"),
            (tally.disliked, "they pressed ❌ on"),
            (tally.miss, "don't fit"),
            (tally.repeat, "repeat one that fits"),
            (tally.waiting, "are still to be read"),
        ];
        let total = counts.iter().map(|(count, _)| count).sum::<usize>();
        let counts = counts
            .iter()
            .filter(|(count, _)| *count > 0)
            .map(|(count, what)| format!("{count} {what}"))
            .collect::<Vec<_>>();

        let found = match (total, tally.stale) {
            (0, _) => "nothing yet".to_owned(),
            (_, 0) => format!("{total} things: {}", counts.join(", ")),
            (_, stale) => format!(
                "{total} things: {}; {stale} of them were read before the latest change to this request, and \
                 are read again once a finder posts them again",
                counts.join(", ")
            ),
        };

        Self {
            found: Some(found),
            ..self
        }
    }
}

impl<'a> TryFrom<&'a Request> for RequestOut<'a> {
    type Error = serde_json::Error;

    fn try_from(request: &'a Request) -> Result<Self, serde_json::Error> {
        let state = match request.state() {
            RequestState::Searching => "searching",
            RequestState::Paused => "paused",
            RequestState::Ended => "ended",
        };
        let latest_change = match request.latest_change() {
            LatestChange::Owed => {
                "kept, and goes to the broker by itself, usually once your turn ends"
            }
            LatestChange::Taken => "the broker has it",
        };

        Ok(Self {
            id: request.id().uuid(),
            state,
            revision: request.revision(),
            terms: serde_json::from_str(request.terms().json())?,
            notes: request.notes(),
            latest_change,
            found: None,
        })
    }
}

#[derive(Serialize)]
pub struct StartedBeforeOut<'a> {
    pub started_before: RequestOut<'a>,
    pub why: &'static str,
}

#[derive(Serialize)]
pub struct StatusOut<'a> {
    request: RequestOut<'a>,
    latest_order: Option<OrderOut<'a>>,
}

impl<'a> TryFrom<&'a Status> for StatusOut<'a> {
    type Error = serde_json::Error;

    fn try_from(status: &'a Status) -> Result<Self, serde_json::Error> {
        let request = RequestOut::try_from(status.request())?.with_found(status.tally());
        let latest_order = status.order().map(OrderOut::from);

        Ok(Self {
            request,
            latest_order,
        })
    }
}

#[derive(Serialize)]
struct OrderOut<'a> {
    // the terms it was published with, which a change since has left behind
    terms: &'a RawValue,
    #[serde(with = "time::serde::rfc3339")]
    published_at: OffsetDateTime,
    state: &'static str,
    finders: Vec<OfferOut<'a>>,
}

impl<'a> From<&'a OrderRead> for OrderOut<'a> {
    fn from(read: &'a OrderRead) -> Self {
        Self {
            terms: read.order().content().json(),
            published_at: read.order().published_at(),
            state: read.order().state().name(),
            finders: read.offers().iter().map(OfferOut::from).collect(),
        }
    }
}

#[derive(Serialize)]
struct OfferOut<'a> {
    finder: &'a str,
    answer: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'a str>,
    findings: u64,
}

impl<'a> From<&'a Offer> for OfferOut<'a> {
    fn from(offer: &'a Offer) -> Self {
        Self {
            finder: offer.finder().as_str(),
            answer: offer.answered().map_or("none yet", |answered| answered.answer().name()),
            reason: offer.answered().and_then(|answered| answered.reason()),
            findings: offer.findings(),
        }
    }
}
