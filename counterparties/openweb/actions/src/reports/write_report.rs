use async_trait::async_trait;
use counterparty::taking::courier::{Courier, Parcel};
use counterparty::taking::look::{Again, Look, LookError};
use counterparty::taking::open_orders::OpenOrder;
use counterparty_domain::report::Inquiry;
use time::OffsetDateTime;
use tracing::info;

use crate::researcher::Researcher;

// what an order's one finding is reserved as, so a counterparty that restarts never posts a second
const REPORT: &str = "report";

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

        let parcel = Parcel::report(&report, OffsetDateTime::now_utc());
        courier.deliver(REPORT, &parcel).await?;

        info!(order = %order.id(), claims = report.claims(), "reported");

        Ok(Again::Never)
    }
}

#[cfg(test)]
mod tests {
    use counterparty::taking::testing::{FakeBroker, order};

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
        let readies = broker.readies.lock().await;
        let files = uploads.iter().map(|(_, _, file)| file.name()).collect::<Vec<_>>();
        let titles = readies.iter().map(|(_, _, envelope)| envelope.title()).collect::<Vec<_>>();

        assert_eq!(*researcher.researched.lock().await, 1);
        assert_eq!(files, ["report.json"]);
        assert_eq!(titles, ["Report: Big stroller"]);
    }
}
