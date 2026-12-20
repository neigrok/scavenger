use order_content::terms::SegmentIn;
use researcher_domain::brief::{Brief, Need, Weight};
use researcher_domain::conclusion::{Conclusion, GuideLine, Judged, Want};
use researcher_domain::dossier::{Answered, Claim, Report};
use researcher_domain::lookups::{Inquiry, Lookups, Market};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use serde_json::{Map, Value};

// a research order's content (docs/research-orders.md §1)
#[derive(Deserialize)]
pub struct BriefIn {
    want: String,
    #[serde(default)]
    extra: BriefExtraIn,
}

#[derive(Default, Deserialize)]
struct BriefExtraIn {
    #[serde(default)]
    brief: String,
    #[serde(default)]
    needs: Vec<NeedIn>,
    #[serde(default)]
    notes: String,
}

#[derive(Deserialize)]
struct NeedIn {
    what: String,
    weight: WeightIn,
    #[serde(default)]
    why: String,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum WeightIn {
    Safety,
    Must,
    Nice,
}

impl BriefIn {
    pub fn brief(&self) -> Brief {
        let needs = self.extra.needs.iter().map(|need| {
            let weight = match need.weight {
                WeightIn::Safety => Weight::Safety,
                WeightIn::Must => Weight::Must,
                WeightIn::Nice => Weight::Nice,
            };

            Need::new(&need.what, weight, &need.why)
        });

        Brief::new(
            &self.want,
            &self.extra.brief,
            needs.collect(),
            &self.extra.notes,
        )
    }
}

// the order that asks for an inquiry's report (docs/report-orders.md §1)
#[derive(Serialize)]
pub struct ReportOrderOut<'a> {
    answer: &'static str,
    want: &'a str,
    extra: QuestionsOut<'a>,
}

#[derive(Serialize)]
struct QuestionsOut<'a> {
    questions: &'a [String],
}

impl<'a> From<&'a Inquiry> for ReportOrderOut<'a> {
    fn from(inquiry: &'a Inquiry) -> Self {
        Self {
            answer: "report",
            want: inquiry.about(),
            extra: QuestionsOut {
                questions: inquiry.questions(),
            },
        }
    }
}

// the order that asks for a market (docs/market-orders.md §1): its segment, answered with a market
#[derive(Serialize)]
pub struct MarketOrderOut {
    answer: &'static str,
    #[serde(flatten)]
    segment: Map<String, Value>,
}

impl MarketOrderOut {
    pub fn new(market: &Market) -> Result<Self, serde_json::Error> {
        Ok(Self {
            answer: "market",
            segment: serde_json::from_str(market.segment())?,
        })
    }
}

// a report order's content without its answer, read back
#[derive(Deserialize)]
struct ReportOrderIn {
    want: String,
    extra: QuestionsIn,
}

#[derive(Deserialize)]
struct QuestionsIn {
    questions: Vec<String>,
}

// what the orders research placed ask for, read back from their contents: an order that reads as neither a report's nor
// a market's is none of research's
pub fn asked_lookups(contents: &[&str]) -> Lookups {
    let mut inquiries = Vec::new();
    let mut markets = Vec::new();
    for content in contents {
        let Ok(mut content) = serde_json::from_str::<Map<String, Value>>(content) else {
            continue;
        };
        let answer = content.remove("answer");

        match answer.as_ref().and_then(Value::as_str) {
            Some("report") => {
                let report = serde_json::from_value::<ReportOrderIn>(Value::Object(content));
                if let Ok(report) = report {
                    inquiries.push(Inquiry::new(&report.want, &report.extra.questions));
                }
            }
            Some("market") => {
                let segment = serde_json::from_value::<SegmentIn>(Value::Object(content));
                if let Ok(segment) = segment
                    && let Ok(json) = segment.json()
                {
                    markets.push(Market::new(segment.want(), &json));
                }
            }
            Some(_) | None => {}
        }
    }

    Lookups::new(inquiries, markets)
}

// a report's file (docs/report-orders.md §3)
#[derive(Deserialize)]
pub struct ReportIn {
    about: String,
    answers: Vec<AnsweredIn>,
}

#[derive(Deserialize)]
struct AnsweredIn {
    question: String,
    in_short: Option<String>,
    claims: Vec<ClaimIn>,
}

#[derive(Deserialize)]
struct ClaimIn {
    says: String,
    who: String,
    when: Option<String>,
    url: String,
}

impl From<ReportIn> for Report {
    fn from(report: ReportIn) -> Self {
        let answers = report.answers.iter().map(|answered| {
            // what can't be looked at where it was said is no claim
            let claims = answered.claims.iter().filter(|claim| {
                claim.url.starts_with("https://") || claim.url.starts_with("http://")
            });
            let claims = claims.map(|claim| {
                Claim::new(&claim.says, &claim.who, claim.when.as_deref(), &claim.url)
            });

            Answered::new(
                &answered.question,
                answered.in_short.as_deref(),
                claims.collect(),
            )
        });

        Report::new(&report.about, answers.collect())
    }
}

// research.json (docs/research-orders.md §3)
#[derive(Serialize)]
pub struct ResearchOut<'a> {
    about: &'a str,
    guide: Vec<GuideLineOut<'a>>,
    wants: Vec<WantOut<'a>>,
    needs: Vec<NeedOut<'a>>,
    notes: &'a str,
}

#[derive(Serialize)]
struct GuideLineOut<'a> {
    says: &'a str,
    claims: Vec<ClaimOut<'a>>,
}

#[derive(Serialize)]
struct ClaimOut<'a> {
    says: &'a str,
    who: &'a str,
    when: Option<&'a str>,
    url: &'a str,
}

#[derive(Serialize)]
struct WantOut<'a> {
    name: &'a str,
    terms: &'a RawValue,
    segment: Option<&'a RawValue>,
    judged: Vec<JudgedOut<'a>>,
}

#[derive(Serialize)]
struct NeedOut<'a> {
    what: &'a str,
    weight: &'static str,
    why: &'a str,
}

#[derive(Serialize)]
struct JudgedOut<'a> {
    // the need's `what`
    need: &'a str,
    meets: &'static str,
    why: &'a str,
    claim: Option<ClaimOut<'a>>,
}

impl<'a> ResearchOut<'a> {
    pub fn new(brief: &'a Brief, conclusion: &'a Conclusion) -> Result<Self, serde_json::Error> {
        let wants = conclusion.wants().iter().map(|want: &'a Want| {
            let segment = want.segment().map(serde_json::from_str).transpose()?;

            Ok(WantOut {
                name: want.name(),
                terms: serde_json::from_str(want.terms())?,
                segment,
                judged: want.judged().iter().map(JudgedOut::from).collect(),
            })
        });
        let needs = conclusion.needs().iter().map(|need| NeedOut {
            what: need.what(),
            weight: need.weight().name(),
            why: need.why(),
        });

        Ok(Self {
            about: brief.want(),
            guide: conclusion.guide().iter().map(GuideLineOut::from).collect(),
            wants: wants.collect::<Result<_, serde_json::Error>>()?,
            needs: needs.collect(),
            notes: conclusion.notes(),
        })
    }
}

impl<'a> From<&'a GuideLine> for GuideLineOut<'a> {
    fn from(line: &'a GuideLine) -> Self {
        Self {
            says: line.says(),
            claims: line.sources().iter().map(ClaimOut::from).collect(),
        }
    }
}

impl<'a> From<&'a Judged> for JudgedOut<'a> {
    fn from(judged: &'a Judged) -> Self {
        Self {
            need: judged.need().what(),
            meets: judged.meets().name(),
            why: judged.why(),
            claim: judged.source().map(ClaimOut::from),
        }
    }
}

impl<'a> From<&'a Claim> for ClaimOut<'a> {
    fn from(claim: &'a Claim) -> Self {
        Self {
            says: claim.says(),
            who: claim.who(),
            when: claim.when(),
            url: claim.url(),
        }
    }
}
