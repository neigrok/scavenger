use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use shopper_actions::repositories::{CommitError, StoreError, TaskReportRepository};
use shopper_domain::listing::ListingNumber;
use shopper_domain::needs::{Judged, Meets, Need, Weight};
use shopper_domain::picks::Warning;
use shopper_domain::report::Claim;
use shopper_domain::task::TaskId;
use shopper_domain::task_picks::{ListingPassedOver, ListingPick, ListingPicks};
use shopper_domain::task_report::{ReportBody, ReportNumber, TaskReport};
use sqlx::{SqliteConnection, SqlitePool};
use uuid::Uuid;

pub struct TaskReportStore {
    pool: SqlitePool,
}

impl TaskReportStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn insert(
        connection: &mut SqliteConnection,
        report: &TaskReport,
    ) -> Result<(), CommitError> {
        let body = serde_json::to_string(&ReportBodyDocument::from(report.body()))
            .map_err(|error| StoreError::new("write a report", &error.to_string()))?;
        sqlx::query(
            "INSERT INTO reports (task, number, body) VALUES (?, ?, ?) \
             ON CONFLICT (task, number) DO NOTHING",
        )
        .bind(report.task().to_string())
        .bind(i64::from(report.number().value()))
        .bind(body)
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a report", &error.to_string()))?;
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum ReportBodyDocument {
    Words {
        text: String,
    },
    Picks {
        advice: String,
        needs: Vec<NeedDoc>,
        warnings: Vec<WarningDoc>,
        picks: Vec<PickDoc>,
        passed_over: Vec<PassedOverDoc>,
    },
}

#[derive(Serialize, Deserialize)]
struct NeedDoc {
    what: String,
    weight: String,
    why: String,
}
#[derive(Clone, Serialize, Deserialize)]
struct ClaimDoc {
    says: String,
    who: String,
    when: Option<String>,
    url: String,
}
#[derive(Serialize, Deserialize)]
struct JudgedDoc {
    need: String,
    meets: String,
    why: String,
    source: Option<ClaimDoc>,
}
#[derive(Serialize, Deserialize)]
struct PickDoc {
    listing: u32,
    name: String,
    price: Option<String>,
    market: Option<String>,
    speaks_for: String,
    speaks_against: Option<String>,
    judged: Vec<JudgedDoc>,
}
#[derive(Serialize, Deserialize)]
struct WarningDoc {
    text: String,
    source: ClaimDoc,
}
#[derive(Serialize, Deserialize)]
struct PassedOverDoc {
    why: String,
    listings: Vec<u32>,
}

impl From<&Claim> for ClaimDoc {
    fn from(c: &Claim) -> Self {
        Self {
            says: c.says().to_owned(),
            who: c.who().to_owned(),
            when: c.when().map(str::to_owned),
            url: c.url().to_owned(),
        }
    }
}
impl From<ClaimDoc> for Claim {
    fn from(c: ClaimDoc) -> Self {
        Claim::new(&c.says, &c.who, c.when.as_deref(), &c.url)
    }
}
impl From<&Need> for NeedDoc {
    fn from(n: &Need) -> Self {
        Self {
            what: n.what().to_owned(),
            weight: n.weight().name().to_owned(),
            why: n.why().to_owned(),
        }
    }
}
impl NeedDoc {
    fn need(&self) -> Result<Need, StoreError> {
        let weight = match self.weight.as_str() {
            "safety" => Weight::Safety,
            "must" => Weight::Must,
            "nice" => Weight::Nice,
            other => {
                return Err(StoreError::new(
                    "read a pick",
                    &format!("weight {other} unknown"),
                ));
            }
        };
        Ok(Need::new(&self.what, weight, &self.why))
    }
}
impl From<&Judged> for JudgedDoc {
    fn from(j: &Judged) -> Self {
        Self {
            need: j.need().what().to_owned(),
            meets: j.meets().name().to_owned(),
            why: j.why().to_owned(),
            source: j.source().map(ClaimDoc::from),
        }
    }
}
impl JudgedDoc {
    fn judged(&self, needs: &[Need]) -> Result<Judged, StoreError> {
        let need = needs
            .iter()
            .find(|n| n.what() == self.need)
            .cloned()
            .ok_or_else(|| StoreError::new("read a pick", "need unknown"))?;
        let meets = match self.meets.as_str() {
            "yes" => Meets::Yes,
            "partly" => Meets::Partly,
            "no" => Meets::No,
            "unknown" => Meets::Unknown,
            other => {
                return Err(StoreError::new(
                    "read a pick",
                    &format!("meets {other} unknown"),
                ));
            }
        };
        let source = self.source.clone().map(Claim::from);
        Ok(Judged::new(&need, meets, &self.why).with_source(source))
    }
}

impl From<&ReportBody> for ReportBodyDocument {
    fn from(body: &ReportBody) -> Self {
        match body {
            ReportBody::Words(text) => Self::Words { text: text.clone() },
            ReportBody::Picks(p) => Self::Picks {
                advice: p.advice().to_owned(),
                needs: p
                    .picks()
                    .iter()
                    .flat_map(|pick| pick.judged())
                    .map(|j| NeedDoc::from(j.need()))
                    .collect::<Vec<_>>(),
                warnings: p
                    .warnings()
                    .iter()
                    .map(|w| WarningDoc {
                        text: w.text().to_owned(),
                        source: ClaimDoc::from(w.source()),
                    })
                    .collect(),
                picks: p
                    .picks()
                    .iter()
                    .map(|pick| PickDoc {
                        listing: pick.listing().value(),
                        name: pick.name().to_owned(),
                        price: pick.price().map(str::to_owned),
                        market: pick.market().map(str::to_owned),
                        speaks_for: pick.speaks_for().to_owned(),
                        speaks_against: pick.speaks_against().map(str::to_owned),
                        judged: pick.judged().iter().map(JudgedDoc::from).collect(),
                    })
                    .collect(),
                passed_over: p
                    .passed_over()
                    .iter()
                    .map(|p| PassedOverDoc {
                        why: p.why().to_owned(),
                        listings: p.listings().iter().map(|l| l.value()).collect(),
                    })
                    .collect(),
            },
        }
    }
}

impl TryFrom<ReportBodyDocument> for ReportBody {
    type Error = StoreError;

    fn try_from(document: ReportBodyDocument) -> Result<Self, Self::Error> {
        Ok(match document {
            ReportBodyDocument::Words { text } => ReportBody::Words(text),
            ReportBodyDocument::Picks {
                advice,
                needs,
                warnings,
                picks,
                passed_over,
            } => {
                let needs = needs.iter().map(NeedDoc::need).collect::<Result<Vec<_>, _>>()?;
                let picks = picks
                    .into_iter()
                    .map(|p| {
                        let judged = p
                            .judged
                            .iter()
                            .map(|j| j.judged(&needs))
                            .collect::<Result<Vec<_>, _>>()?;
                        Ok(ListingPick::new(
                            ListingNumber::new(p.listing),
                            &p.name,
                            p.price.as_deref(),
                            p.market.as_deref(),
                            &p.speaks_for,
                            p.speaks_against.as_deref(),
                            judged,
                        ))
                    })
                    .collect::<Result<Vec<_>, StoreError>>()?;
                let warnings = warnings
                    .into_iter()
                    .map(|w| Warning::new(&w.text, Claim::from(w.source)))
                    .collect();
                let passed_over = passed_over
                    .into_iter()
                    .map(|p| {
                        ListingPassedOver::new(
                            &p.why,
                            p.listings.into_iter().map(ListingNumber::new).collect(),
                        )
                    })
                    .collect();
                ReportBody::Picks(ListingPicks::new(&advice, warnings, picks, passed_over))
            }
        })
    }
}

#[derive(sqlx::FromRow)]
struct ReportRow {
    task: String,
    number: i64,
    body: String,
}

fn report(row: ReportRow) -> Result<TaskReport, StoreError> {
    let task = Uuid::parse_str(&row.task)
        .map(TaskId::new)
        .map_err(|error| StoreError::new("read a report", &error.to_string()))?;
    let body: ReportBodyDocument = serde_json::from_str(&row.body)
        .map_err(|error| StoreError::new("read a report", &error.to_string()))?;
    let number = u32::try_from(row.number)
        .map_err(|error| StoreError::new("read a report", &error.to_string()))?;
    Ok(TaskReport::new(
        task,
        ReportNumber::new(number),
        ReportBody::try_from(body)?,
    ))
}

#[async_trait]
impl TaskReportRepository for TaskReportStore {
    async fn by_task(&self, task: TaskId) -> Result<Vec<TaskReport>, StoreError> {
        let rows = sqlx::query_as::<_, ReportRow>(
            "SELECT task, number, body FROM reports WHERE task = ? ORDER BY number",
        )
        .bind(task.to_string())
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read a task's reports", &error.to_string()))?;
        rows.into_iter().map(report).collect()
    }

    async fn next_number(&self, task: TaskId) -> Result<ReportNumber, StoreError> {
        let number: Option<i64> =
            sqlx::query_scalar("SELECT MAX(number) FROM reports WHERE task = ?")
                .bind(task.to_string())
                .fetch_one(&self.pool)
                .await
                .map_err(|error| {
                    StoreError::new("read the next report number", &error.to_string())
                })?;
        Ok(ReportNumber::new(
            number.map_or(1, |value| value as u32 + 1),
        ))
    }
}
