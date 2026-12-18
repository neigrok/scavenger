use async_trait::async_trait;
use counterparty::taking::broker::{Envelope, File};
use counterparty::taking::courier::{Courier, Parcel};
use counterparty::taking::look::{Again, Look, LookError};
use counterparty::taking::open_orders::OpenOrder;
use openweb_domain::inquiry::Inquiry;
use openweb_domain::report::{Answered, Claim, Report};
use serde::Serialize;
use time::OffsetDateTime;
use tracing::info;

use crate::researcher::Researcher;

// what an order's one finding is reserved as, so a counterparty that restarts never posts a second
const REPORT: &str = "report";

// report.json (docs/report-orders.md §3)
#[derive(Serialize)]
struct ReportOut<'a> {
    about: &'a str,
    answers: Vec<AnsweredOut<'a>>,
}

#[derive(Serialize)]
struct AnsweredOut<'a> {
    question: &'a str,
    in_short: Option<&'a str>,
    claims: Vec<ClaimOut<'a>>,
}

#[derive(Serialize)]
struct ClaimOut<'a> {
    says: &'a str,
    who: &'a str,
    when: Option<&'a str>,
    url: &'a str,
}

impl<'a> From<&'a Report> for ReportOut<'a> {
    fn from(report: &'a Report) -> Self {
        Self {
            about: report.about(),
            answers: report.answers().iter().map(AnsweredOut::from).collect(),
        }
    }
}

impl<'a> From<&'a Answered> for AnsweredOut<'a> {
    fn from(answered: &'a Answered) -> Self {
        Self {
            question: answered.question(),
            in_short: answered.in_short(),
            claims: answered.claims().iter().map(ClaimOut::from).collect(),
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

// looks an order's inquiry up once, and hands it the report
pub struct WriteReport<'a> {
    researcher: &'a dyn Researcher,
}

impl<'a> WriteReport<'a> {
    pub fn new(researcher: &'a dyn Researcher) -> Self {
        Self { researcher }
    }
}

#[async_trait]
impl Look<Inquiry, ()> for WriteReport<'_> {
    async fn look(
        &self,
        order: &OpenOrder<Inquiry>,
        _: &mut (),
        courier: &Courier<'_>,
    ) -> Result<Again, LookError> {
        if courier.holds(REPORT) {
            return Ok(Again::Never);
        }

        let report = self.researcher.research(order.query()).await?;

        let written = serde_json::to_vec(&ReportOut::from(&report))
            .map_err(|error| LookError::new(&format!("the report can't be written: {error}")))?;
        let envelope = Envelope::new(
            OffsetDateTime::now_utc(),
            &format!("Report: {}", report.about()),
        );
        let parcel = Parcel::new(envelope).with_file(
            File::new("report.json", "application/json", written),
            "report",
        );

        courier.deliver(REPORT, &parcel).await?;

        info!(order = %order.id(), claims = report.claims(), "reported");

        Ok(Again::Never)
    }
}

#[cfg(test)]
mod tests {
    use counterparty::taking::testing::{FakeBroker, order};
    use serde_json::{Value, json};

    use super::*;
    use crate::testing::FakeResearcher;

    #[tokio::test]
    async fn an_order_gets_one_report_however_often_the_counterparty_starts_over() {
        let broker = FakeBroker::new();
        let researcher = FakeResearcher::new();
        let questions = ["Was it recalled?", "What breaks?"].map(str::to_owned);
        let inquiry = Inquiry::new("Big stroller", &questions);
        let order = OpenOrder::new(order(1, "{}"), inquiry);
        let look = WriteReport::new(&researcher);

        for _ in 0..2 {
            let courier = Courier::assigned(&broker, order.id()).await.unwrap();
            let again = look.look(&order, &mut (), &courier).await.unwrap();

            assert!(matches!(again, Again::Never));
        }

        let uploads = broker.uploads.lock().await;
        let report = serde_json::from_slice::<Value>(uploads[0].2.bytes()).unwrap();
        let readies = broker.readies.lock().await;

        assert_eq!(*researcher.researched.lock().await, 1);
        assert_eq!(uploads.len(), 1);
        assert_eq!(readies[0].2.title(), "Report: Big stroller");
        assert_eq!(readies[0].2.roles()["report.json"], "report");
        assert_eq!(
            report,
            json!({
                "about": "Big stroller",
                "answers": [
                    {
                        "question": "Was it recalled?",
                        "in_short": "It was.",
                        "claims": [{
                            "says": "1,000 were recalled.",
                            "who": "A recall",
                            "when": "Jan 2026",
                            "url": "https://example.com/recalls/1",
                        }],
                    },
                    { "question": "What breaks?", "in_short": null, "claims": [] },
                ],
            })
        );
    }
}
