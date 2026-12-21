use serde::{Deserialize, Serialize};
use shopper_actions::repositories::StoreError;
use shopper_domain::candidate::CandidateNumber;
use shopper_domain::goal::{
    Goal, Inquiry, InquiryNumber, NewInquiry, NewWant, Terms, Want, WantNumber,
};
use shopper_domain::market::{Segment, SegmentId};
use shopper_domain::needs::{Judged, Meets, Need, Weight};
use shopper_domain::picks::{Ending, PassedOver, Pick, Picks, Shortlist, Warning};
use shopper_domain::report::{Answered, Claim, Report};
use shopper_domain::research::{Assessment, GuideLine, Research};
use shopper_domain::search::{
    CounterpartyId, OrderId, Search, SearchState, Sought, Source, SourceState,
};
use shopper_domain::watch::{Round, Watch};
use time::OffsetDateTime;
use uuid::Uuid;

// the parts of an errand no query reads, as JSON in its row: what is renamed here needs a migration, and what is added
// has a default, since the rows from before don't have it

pub fn written<T: Serialize>(document: &T) -> Result<String, StoreError> {
    serde_json::to_string(document)
        .map_err(|error| StoreError::new("write a part of an errand", &error.to_string()))
}

pub fn read<'a, T: Deserialize<'a>>(json: &'a str) -> Result<T, StoreError> {
    serde_json::from_str(json)
        .map_err(|error| StoreError::new("read a part of an errand", &error.to_string()))
}

pub fn milliseconds(time: OffsetDateTime) -> i64 {
    (time.unix_timestamp_nanos() / 1_000_000) as i64
}

pub fn time(milliseconds: i64) -> Result<OffsetDateTime, StoreError> {
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(milliseconds) * 1_000_000)
        .map_err(|error| StoreError::new("read a time", &error.to_string()))
}

#[derive(Serialize, Deserialize)]
pub struct GoalDocument {
    title: String,
    #[serde(default)]
    brief: String,
    wants: Vec<WantDocument>,
    #[serde(default)]
    inquiries: Vec<InquiryDocument>,
    #[serde(default)]
    needs: Vec<NeedDocument>,
    notes: String,
    revision: u32,
}

#[derive(Serialize, Deserialize)]
struct InquiryDocument {
    number: u32,
    about: String,
    questions: Vec<String>,
    revision: u32,
}

#[derive(Serialize, Deserialize)]
struct WantDocument {
    number: u32,
    name: String,
    terms: String,
    #[serde(default)]
    segment: Option<String>,
    revision: u32,
}

#[derive(Serialize, Deserialize)]
struct NeedDocument {
    what: String,
    weight: WeightDocument,
    why: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum WeightDocument {
    Safety,
    Must,
    Nice,
}

impl From<&Need> for NeedDocument {
    fn from(need: &Need) -> Self {
        Self {
            what: need.what().to_owned(),
            weight: match need.weight() {
                Weight::Safety => WeightDocument::Safety,
                Weight::Must => WeightDocument::Must,
                Weight::Nice => WeightDocument::Nice,
            },
            why: need.why().to_owned(),
        }
    }
}

impl From<NeedDocument> for Need {
    fn from(document: NeedDocument) -> Self {
        let weight = match document.weight {
            WeightDocument::Safety => Weight::Safety,
            WeightDocument::Must => Weight::Must,
            WeightDocument::Nice => Weight::Nice,
        };

        Need::new(&document.what, weight, &document.why)
    }
}

#[derive(Serialize, Deserialize)]
struct JudgedDocument {
    need: NeedDocument,
    meets: MeetsDocument,
    why: String,
    source: Option<ClaimDocument>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum MeetsDocument {
    Yes,
    Partly,
    No,
    Unknown,
}

impl From<&Judged> for JudgedDocument {
    fn from(judged: &Judged) -> Self {
        Self {
            need: NeedDocument::from(judged.need()),
            meets: match judged.meets() {
                Meets::Yes => MeetsDocument::Yes,
                Meets::Partly => MeetsDocument::Partly,
                Meets::No => MeetsDocument::No,
                Meets::Unknown => MeetsDocument::Unknown,
            },
            why: judged.why().to_owned(),
            source: judged.source().map(ClaimDocument::from),
        }
    }
}

impl From<JudgedDocument> for Judged {
    fn from(document: JudgedDocument) -> Self {
        let meets = match document.meets {
            MeetsDocument::Yes => Meets::Yes,
            MeetsDocument::Partly => Meets::Partly,
            MeetsDocument::No => Meets::No,
            MeetsDocument::Unknown => Meets::Unknown,
        };

        Judged::new(&Need::from(document.need), meets, &document.why)
            .with_source(document.source.map(Claim::from))
    }
}

impl From<&Goal> for GoalDocument {
    fn from(goal: &Goal) -> Self {
        let wants = goal.wants().iter().map(|want| WantDocument {
            number: want.number().value(),
            name: want.name().to_owned(),
            terms: want.terms().json().to_owned(),
            segment: want.segment().map(|segment| segment.json().to_owned()),
            revision: want.revision(),
        });
        let inquiries = goal.inquiries().iter().map(|inquiry| InquiryDocument {
            number: inquiry.number().value(),
            about: inquiry.about().to_owned(),
            questions: inquiry.questions().to_vec(),
            revision: inquiry.revision(),
        });

        Self {
            title: goal.title().to_owned(),
            brief: goal.brief().to_owned(),
            wants: wants.collect(),
            inquiries: inquiries.collect(),
            needs: goal.needs().iter().map(NeedDocument::from).collect(),
            notes: goal.notes().to_owned(),
            revision: goal.revision(),
        }
    }
}

impl From<GoalDocument> for Goal {
    fn from(document: GoalDocument) -> Self {
        let wants = document.wants.iter().map(|want| {
            let segment = want.segment.as_deref().map(Segment::new);
            let named = NewWant::new(&want.name, Terms::new(&want.terms)).with_segment(segment);
            Want::new(WantNumber::new(want.number), &named, want.revision)
        });
        let inquiries = document.inquiries.iter().map(|inquiry| {
            let asked = NewInquiry::new(&inquiry.about, &inquiry.questions);
            Inquiry::new(InquiryNumber::new(inquiry.number), &asked, inquiry.revision)
        });
        Goal::restored(
            &document.title,
            &document.brief,
            wants.collect(),
            inquiries.collect(),
            document.needs.into_iter().map(Need::from).collect(),
            &document.notes,
            document.revision,
        )
    }
}

#[derive(Serialize, Deserialize)]
struct ClaimDocument {
    says: String,
    who: String,
    when: Option<String>,
    url: String,
}

impl From<&Claim> for ClaimDocument {
    fn from(claim: &Claim) -> Self {
        Self {
            says: claim.says().to_owned(),
            who: claim.who().to_owned(),
            when: claim.when().map(str::to_owned),
            url: claim.url().to_owned(),
        }
    }
}

impl From<ClaimDocument> for Claim {
    fn from(document: ClaimDocument) -> Self {
        Claim::new(
            &document.says,
            &document.who,
            document.when.as_deref(),
            &document.url,
        )
    }
}

#[derive(Serialize, Deserialize)]
pub struct ResearchDocument {
    guide: Option<Vec<GuideLineDocument>>,
    #[serde(default)]
    assessments: Vec<AssessmentDocument>,
}

#[derive(Serialize, Deserialize)]
struct AssessmentDocument {
    name: String,
    judged: Vec<JudgedDocument>,
}

#[derive(Serialize, Deserialize)]
struct GuideLineDocument {
    says: String,
    sources: Vec<ClaimDocument>,
}

impl From<&Research> for ResearchDocument {
    fn from(research: &Research) -> Self {
        let guide = research.guide().map(|guide| {
            let lines = guide.iter().map(|line| GuideLineDocument {
                says: line.says().to_owned(),
                sources: line.sources().iter().map(ClaimDocument::from).collect(),
            });
            lines.collect()
        });
        let assessments = research.assessments().iter().map(|assessment| AssessmentDocument {
            name: assessment.name().to_owned(),
            judged: assessment.judged().iter().map(JudgedDocument::from).collect(),
        });

        Self {
            guide,
            assessments: assessments.collect(),
        }
    }
}

impl From<ResearchDocument> for Research {
    fn from(document: ResearchDocument) -> Self {
        let guide = document.guide.map(|guide| {
            let lines = guide.into_iter().map(|line| {
                let sources = line.sources.into_iter().map(Claim::from);
                GuideLine::new(&line.says, sources.collect())
            });
            lines.collect()
        });

        let assessments = document.assessments.into_iter().map(|assessment| {
            let judged = assessment.judged.into_iter().map(Judged::from);
            Assessment::new(&assessment.name, judged.collect())
        });

        Research::restored(guide, assessments.collect())
    }
}

#[derive(Serialize, Deserialize)]
pub struct ReportDocument {
    about: String,
    answers: Vec<AnsweredDocument>,
}

#[derive(Serialize, Deserialize)]
pub struct AnsweredDocument {
    question: String,
    in_short: Option<String>,
    claims: Vec<ClaimDocument>,
}

impl From<&Report> for ReportDocument {
    fn from(report: &Report) -> Self {
        let answers = report.answers().iter().map(|answered| AnsweredDocument {
            question: answered.question().to_owned(),
            in_short: answered.in_short().map(str::to_owned),
            claims: answered.claims().iter().map(ClaimDocument::from).collect(),
        });

        Self {
            about: report.about().to_owned(),
            answers: answers.collect(),
        }
    }
}

impl From<ReportDocument> for Report {
    fn from(document: ReportDocument) -> Self {
        let answers = document.answers.into_iter().map(|answered| {
            Answered::new(
                &answered.question,
                answered.in_short.as_deref(),
                answered.claims.into_iter().map(Claim::from).collect(),
            )
        });

        Report::new(&document.about, answers.collect())
    }
}

#[derive(Serialize, Deserialize)]
pub struct SearchDocument {
    order: Uuid,
    // the number of the want it looks for, or else of the inquiry it is a report on, or else the segment whose market it
    // asks for, or else that it asks for research
    want: Option<u32>,
    #[serde(default)]
    inquiry: Option<u32>,
    #[serde(default)]
    segment: Option<Uuid>,
    #[serde(default)]
    research: bool,
    #[serde(default)]
    reports: Vec<ReportDocument>,
    revision: u32,
    // the watch it goes on for
    #[serde(default)]
    watch: Option<u32>,
    state: SearchStateDocument,
    sources: Vec<SourceDocument>,
    placed_at: i64,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SearchStateDocument {
    Due,
    Open,
    Closed,
    Failed,
}

#[derive(Serialize, Deserialize)]
struct SourceDocument {
    counterparty: String,
    title: String,
    state: SourceStateDocument,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SourceStateDocument {
    Asked,
    Looking,
    Done,
    Failing { reason: String },
    NotForThis { reason: String },
}

impl From<&Search> for SearchDocument {
    fn from(search: &Search) -> Self {
        let sources = search.sources().iter().map(|source| SourceDocument {
            counterparty: source.counterparty().as_str().to_owned(),
            title: source.title().to_owned(),
            state: match source.state() {
                SourceState::Asked => SourceStateDocument::Asked,
                SourceState::Looking => SourceStateDocument::Looking,
                SourceState::Done => SourceStateDocument::Done,
                SourceState::Failing { reason } => SourceStateDocument::Failing {
                    reason: reason.clone(),
                },
                SourceState::NotForThis { reason } => SourceStateDocument::NotForThis {
                    reason: reason.clone(),
                },
            },
        });

        let (want, inquiry, segment, research) = match search.sought() {
            Sought::Things(want) => (Some(want.value()), None, None, false),
            Sought::Report { inquiry, .. } => (None, Some(inquiry.value()), None, false),
            Sought::Market(segment) => (None, None, Some(segment.uuid()), false),
            Sought::Research => (None, None, None, true),
        };

        Self {
            order: search.order().uuid(),
            want,
            inquiry,
            segment,
            research,
            reports: search.reports().iter().map(ReportDocument::from).collect(),
            revision: search.revision(),
            watch: search.watch(),
            state: match search.state() {
                SearchState::Due => SearchStateDocument::Due,
                SearchState::Open => SearchStateDocument::Open,
                SearchState::Closed => SearchStateDocument::Closed,
                SearchState::Failed => SearchStateDocument::Failed,
            },
            sources: sources.collect(),
            placed_at: milliseconds(search.placed_at()),
        }
    }
}

impl TryFrom<SearchDocument> for Search {
    type Error = StoreError;

    fn try_from(document: SearchDocument) -> Result<Self, StoreError> {
        let state = match document.state {
            SearchStateDocument::Due => SearchState::Due,
            SearchStateDocument::Open => SearchState::Open,
            SearchStateDocument::Closed => SearchState::Closed,
            SearchStateDocument::Failed => SearchState::Failed,
        };
        let sources = document.sources.into_iter().map(|source| {
            let state = match source.state {
                SourceStateDocument::Asked => SourceState::Asked,
                SourceStateDocument::Looking => SourceState::Looking,
                SourceStateDocument::Done => SourceState::Done,
                SourceStateDocument::Failing { reason } => SourceState::Failing { reason },
                SourceStateDocument::NotForThis { reason } => SourceState::NotForThis { reason },
            };
            Source::new(
                CounterpartyId::new(&source.counterparty),
                &source.title,
                state,
            )
        });

        let sought = match (
            document.want,
            document.inquiry,
            document.segment,
            document.research,
        ) {
            (Some(want), None, None, false) => Sought::Things(WantNumber::new(want)),
            (None, Some(inquiry), None, false) => Sought::Report {
                inquiry: InquiryNumber::new(inquiry),
                reports: document.reports.into_iter().map(Report::from).collect(),
            },
            (None, None, Some(segment), false) => Sought::Market(SegmentId::new(segment)),
            (None, None, None, true) => Sought::Research,
            (Some(_), Some(_), _, _)
            | (Some(_), _, Some(_), _)
            | (_, Some(_), Some(_), _)
            | (Some(_), _, _, true)
            | (_, Some(_), _, true)
            | (_, _, Some(_), true)
            | (None, None, None, false) => {
                let reason = format!(
                    "{} is for one of a want, an inquiry, a segment or research",
                    document.order
                );
                return Err(StoreError::new("read a search", &reason));
            }
        };

        let placed = Search::new(
            OrderId::new(document.order),
            sought,
            document.revision,
            time(document.placed_at)?,
        );
        let placed = match document.watch {
            Some(watch) => placed.for_watch(watch),
            None => placed,
        };

        Ok(placed.restored(state, sources.collect()))
    }
}

#[derive(Serialize, Deserialize)]
pub struct PassedOverDocument {
    why: String,
    candidates: Vec<u32>,
}

impl From<&PassedOver> for PassedOverDocument {
    fn from(passed_over: &PassedOver) -> Self {
        let candidates = passed_over.candidates().iter().map(|number| number.value());

        Self {
            why: passed_over.why().to_owned(),
            candidates: candidates.collect(),
        }
    }
}

impl From<PassedOverDocument> for PassedOver {
    fn from(document: PassedOverDocument) -> Self {
        let candidates = document.candidates.into_iter().map(CandidateNumber::new);

        PassedOver::new(&document.why, candidates.collect())
    }
}

#[derive(Serialize, Deserialize)]
pub struct ShortlistDocument {
    kept: Vec<u32>,
    passed_over: Vec<PassedOverDocument>,
}

impl From<&Shortlist> for ShortlistDocument {
    fn from(shortlist: &Shortlist) -> Self {
        Self {
            kept: shortlist.kept().iter().map(|number| number.value()).collect(),
            passed_over: shortlist.passed_over().iter().map(PassedOverDocument::from).collect(),
        }
    }
}

impl From<ShortlistDocument> for Shortlist {
    fn from(document: ShortlistDocument) -> Self {
        let kept = document.kept.into_iter().map(CandidateNumber::new);
        let passed_over = document.passed_over.into_iter().map(PassedOver::from);

        Shortlist::new(kept.collect(), passed_over.collect())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndingDocument {
    Picked {
        advice: String,
        #[serde(default)]
        warnings: Vec<WarningDocument>,
        picks: Vec<PickDocument>,
        passed_over: Vec<PassedOverDocument>,
    },
    Told,
    NothingFound,
    Unresearched,
    Failed,
}

#[derive(Serialize, Deserialize)]
pub struct WarningDocument {
    text: String,
    source: ClaimDocument,
}

#[derive(Serialize, Deserialize)]
pub struct PickDocument {
    candidate: u32,
    name: String,
    price: Option<String>,
    #[serde(default)]
    market: Option<String>,
    speaks_for: String,
    speaks_against: Option<String>,
    #[serde(default)]
    judged: Vec<JudgedDocument>,
}

impl From<&Ending> for EndingDocument {
    fn from(ending: &Ending) -> Self {
        match ending {
            Ending::Picked(picks) => EndingDocument::Picked {
                advice: picks.advice().to_owned(),
                warnings: picks
                    .warnings()
                    .iter()
                    .map(|warning| WarningDocument {
                        text: warning.text().to_owned(),
                        source: ClaimDocument::from(warning.source()),
                    })
                    .collect(),
                picks: picks.picks().iter().map(PickDocument::from).collect(),
                passed_over: picks.passed_over().iter().map(PassedOverDocument::from).collect(),
            },
            Ending::Told => EndingDocument::Told,
            Ending::NothingFound => EndingDocument::NothingFound,
            Ending::Unresearched => EndingDocument::Unresearched,
            Ending::Failed => EndingDocument::Failed,
        }
    }
}

impl From<EndingDocument> for Ending {
    fn from(document: EndingDocument) -> Self {
        match document {
            EndingDocument::Picked {
                advice,
                warnings,
                picks,
                passed_over,
            } => {
                let warnings = warnings
                    .into_iter()
                    .map(|warning| Warning::new(&warning.text, Claim::from(warning.source)));
                let picked = Picks::new(
                    &advice,
                    picks.into_iter().map(Pick::from).collect(),
                    passed_over.into_iter().map(PassedOver::from).collect(),
                );

                Ending::Picked(picked.with_warnings(warnings.collect()))
            }
            EndingDocument::Told => Ending::Told,
            EndingDocument::NothingFound => Ending::NothingFound,
            EndingDocument::Unresearched => Ending::Unresearched,
            EndingDocument::Failed => Ending::Failed,
        }
    }
}

impl From<&Pick> for PickDocument {
    fn from(pick: &Pick) -> Self {
        Self {
            candidate: pick.candidate().value(),
            name: pick.name().to_owned(),
            price: pick.price().map(str::to_owned),
            market: pick.market().map(str::to_owned),
            speaks_for: pick.speaks_for().to_owned(),
            speaks_against: pick.speaks_against().map(str::to_owned),
            judged: pick.judged().iter().map(JudgedDocument::from).collect(),
        }
    }
}

impl From<PickDocument> for Pick {
    fn from(document: PickDocument) -> Self {
        Pick::new(
            CandidateNumber::new(document.candidate),
            &document.name,
            &document.speaks_for,
        )
        .with_price(document.price.as_deref())
        .with_market(document.market.as_deref())
        .with_speaks_against(document.speaks_against.as_deref())
        .with_judged(document.judged.into_iter().map(Judged::from).collect())
    }
}

#[derive(Serialize, Deserialize)]
pub struct WatchDocument {
    number: u32,
    since: i64,
    until: i64,
    ended_at: Option<i64>,
    news: Vec<u32>,
    news_since: Option<i64>,
    rounds: u32,
    looked_at: u32,
    told: u32,
}

impl From<&Watch> for WatchDocument {
    fn from(watch: &Watch) -> Self {
        Self {
            number: watch.number(),
            since: milliseconds(watch.since()),
            until: milliseconds(watch.until()),
            ended_at: watch.ended_at().map(milliseconds),
            news: watch.news().iter().map(|candidate| candidate.value()).collect(),
            news_since: watch.news_since().map(milliseconds),
            rounds: watch.rounds(),
            looked_at: watch.looked_at(),
            told: watch.told(),
        }
    }
}

impl TryFrom<WatchDocument> for Watch {
    type Error = StoreError;

    // what it gathered is given to it again, as it came
    fn try_from(document: WatchDocument) -> Result<Self, StoreError> {
        let ended_at = document.ended_at.map(time).transpose()?;
        let watch = Watch::new(time(document.since)?, time(document.until)?).restored(
            document.number,
            ended_at,
            document.rounds,
            document.looked_at,
            document.told,
        );

        let has_news = !document.news.is_empty();
        let news = document.news.into_iter().map(CandidateNumber::new);
        match document.news_since.map(time).transpose()? {
            Some(since) => {
                Ok(news.fold(watch, |watch, candidate| watch.with_news(candidate, since)))
            }
            None if !has_news => Ok(watch),
            None => Err(StoreError::new(
                "read a watch",
                "it has news, but not since when",
            )),
        }
    }
}

// a round of a watch; the first round of choosing has none
#[derive(Serialize, Deserialize)]
pub struct RoundDocument {
    number: u32,
    news: Vec<u32>,
    before: EndingDocument,
}

impl RoundDocument {
    pub fn new(round: &Round) -> Option<Self> {
        match round {
            Round::First => None,
            Round::News {
                number,
                news,
                before,
            } => Some(Self {
                number: *number,
                news: news.iter().map(|candidate| candidate.value()).collect(),
                before: EndingDocument::from(before),
            }),
        }
    }
}

impl From<RoundDocument> for Round {
    fn from(document: RoundDocument) -> Self {
        Round::News {
            number: document.number,
            news: document.news.into_iter().map(CandidateNumber::new).collect(),
            before: Ending::from(document.before),
        }
    }
}
