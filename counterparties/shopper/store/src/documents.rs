use serde::{Deserialize, Serialize};
use shopper_actions::repositories::StoreError;

pub fn written<T: Serialize>(document: &T) -> Result<String, StoreError> {
    serde_json::to_string(document).map_err(|e| StoreError::new("write a document", &e.to_string()))
}

pub fn read<'a, T: Deserialize<'a>>(json: &'a str) -> Result<T, StoreError> {
    serde_json::from_str(json).map_err(|e| StoreError::new("read a document", &e.to_string()))
}
use shopper_domain::report::{Answered, Claim, Report};
use time::OffsetDateTime;

pub fn milliseconds(time: OffsetDateTime) -> i64 {
    (time.unix_timestamp_nanos() / 1_000_000) as i64
}

pub fn time(milliseconds: i64) -> Result<OffsetDateTime, StoreError> {
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(milliseconds) * 1_000_000)
        .map_err(|error| StoreError::new("read a time", &error.to_string()))
}

#[derive(Serialize, Deserialize)]
pub struct ReportDocument {
    about: String,
    answers: Vec<AnsweredDocument>,
}

#[derive(Serialize, Deserialize)]
struct AnsweredDocument {
    question: String,
    in_short: Option<String>,
    claims: Vec<ClaimDocument>,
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
    fn from(doc: ClaimDocument) -> Self {
        Claim::new(&doc.says, &doc.who, doc.when.as_deref(), &doc.url)
    }
}

impl From<&Report> for ReportDocument {
    fn from(report: &Report) -> Self {
        Self {
            about: report.about().to_owned(),
            answers: report
                .answers()
                .iter()
                .map(|answered| AnsweredDocument {
                    question: answered.question().to_owned(),
                    in_short: answered.in_short().map(str::to_owned),
                    claims: answered.claims().iter().map(ClaimDocument::from).collect(),
                })
                .collect(),
        }
    }
}

impl From<ReportDocument> for Report {
    fn from(doc: ReportDocument) -> Self {
        let answers = doc.answers.into_iter().map(|answered| {
            Answered::new(
                &answered.question,
                answered.in_short.as_deref(),
                answered.claims.into_iter().map(Claim::from).collect(),
            )
        });
        Report::new(&doc.about, answers.collect())
    }
}
