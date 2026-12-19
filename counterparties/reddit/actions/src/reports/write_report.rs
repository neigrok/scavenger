use async_trait::async_trait;
use counterparty::taking::courier::{Courier, Parcel};
use counterparty::taking::look::{Again, Look, LookError};
use counterparty::taking::open_orders::OpenOrder;
use counterparty_domain::report::{Inquiry, Report, Searches};
use futures_util::future::join_all;
use reddit_domain::read::ThreadsRead;
use reddit_domain::shortlist::Shortlist;
use time::OffsetDateTime;
use tracing::{info, warn};

use crate::reader::{ReadError, Reader};
use crate::reddit::Reddit;

// what an order's one finding is reserved as, so a counterparty that restarts never posts a second
const REPORT: &str = "report";

// searches Reddit for an order's inquiry once, reads the threads it shows, and hands the order what they say
pub struct WriteReport<'a> {
    reddit: &'a dyn Reddit,
    reader: &'a dyn Reader,
}

impl<'a> WriteReport<'a> {
    pub fn new(reddit: &'a dyn Reddit, reader: &'a dyn Reader) -> Self {
        Self { reddit, reader }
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

        let inquiry = order.query();
        let written = self.reader.searches(inquiry).await?;
        let searches = Searches::new(inquiry, &written);

        // a search or a thread that fails is passed over, unless all do: then Reddit turns the counterparty away, and
        // the look is tried again
        let mut searched = Vec::new();
        let mut failures = Vec::new();
        for result in
            join_all(searches.queries().iter().map(|query| self.reddit.search(query))).await
        {
            match result {
                Ok(found) => searched.push(found),
                Err(error) => failures.push(error),
            }
        }
        if searched.is_empty()
            && let Some(error) = failures.pop()
        {
            return Err(error.into());
        }

        let shortlist = Shortlist::new(&searched);
        let mut threads = Vec::new();
        for result in
            join_all(shortlist.threads().iter().map(|found| self.reddit.read(found))).await
        {
            match result {
                Ok(thread) => threads.push(thread),
                Err(error) => failures.push(error),
            }
        }
        if threads.is_empty()
            && let Some(error) = failures.pop()
        {
            return Err(error.into());
        }

        for error in &failures {
            warn!(order = %order.id(), %error, "passed over on Reddit");
        }

        // with nothing to read, each question stands without a claim: that nothing was found is an answer too
        let read = ThreadsRead::new(threads);
        let report = match read.is_empty() {
            true => Report::new(inquiry, &[], &read).map_err(ReadError::from)?,
            false => self.reader.report(inquiry, &read).await?,
        };

        let parcel = Parcel::report(&report, OffsetDateTime::now_utc());
        courier.deliver(REPORT, &parcel).await?;

        info!(
            order = %order.id(),
            searches = searches.queries().len(),
            shortlisted = shortlist.threads().len(),
            read = read.threads().len(),
            claims = report.claims(),
            "reported"
        );

        Ok(Again::Never)
    }
}

#[cfg(test)]
mod tests {
    use counterparty::taking::testing::{FakeBroker, order};
    use serde_json::Value;

    use super::*;
    use crate::testing::{FakeReader, FakeReddit};

    #[tokio::test]
    async fn an_order_gets_one_report_on_the_threads_its_searches_show_however_often_the_counterparty_starts_over()
     {
        let broker = FakeBroker::new();
        let reddit = FakeReddit::new();
        let reader = FakeReader::new();
        let questions = ["Was it recalled?", "What breaks?"].map(str::to_owned);
        let order = OpenOrder::new(order(1, "{}"), Inquiry::new("Big stroller", &questions));
        let look = WriteReport::new(&reddit, &reader);

        for _ in 0..2 {
            let courier = Courier::assigned(&broker, order.id()).await.unwrap();
            let again = look.look(&order, &mut (), &courier).await.unwrap();

            assert!(matches!(again, Again::Never));
        }

        let uploads = broker.uploads.lock().await;
        let report = serde_json::from_slice::<Value>(uploads[0].2.bytes()).unwrap();

        assert_eq!(*reader.reported.lock().await, 1);
        assert_eq!(uploads.len(), 1);
        assert_eq!(
            *reddit.searched.lock().await,
            ["Big stroller", "Big stroller recall"]
        );
        assert_eq!(
            report["answers"][0]["claims"][0],
            serde_json::json!({
                "says": "The wheel squeaks.",
                "who": "an owner of a year, r/strollers",
                "when": "Aug 2024",
                "url": "https://www.reddit.com/r/strollers/comments/1abc/big_stroller/c1/",
            })
        );
    }

    #[tokio::test]
    async fn a_look_is_tried_again_while_reddit_turns_every_search_away() {
        let broker = FakeBroker::new();
        let reddit = FakeReddit::turning_away();
        let reader = FakeReader::new();
        let order = OpenOrder::new(
            order(1, "{}"),
            Inquiry::new("Big stroller", &["Was it recalled?".to_owned()]),
        );
        let courier = Courier::assigned(&broker, order.id()).await.unwrap();

        let looked = WriteReport::new(&reddit, &reader).look(&order, &mut (), &courier).await;

        assert_eq!(
            looked.err().map(|error| error.to_string()),
            Some("Reddit: too many requests, 429".to_owned())
        );
        assert_eq!(*reader.reported.lock().await, 0);
        assert!(broker.uploads.lock().await.is_empty());
    }
}
