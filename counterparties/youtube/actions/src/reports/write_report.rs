use async_trait::async_trait;
use counterparty::taking::courier::{Courier, Parcel};
use counterparty::taking::look::{Again, Look, LookError};
use counterparty::taking::open_orders::OpenOrder;
use counterparty_domain::report::{Inquiry, Report};
use futures_util::future::join_all;
use time::OffsetDateTime;
use tracing::{info, warn};
use youtube_domain::watched::Watched;
use youtube_domain::watchlist::{Searches, Shortlist};

use crate::viewer::{ViewError, Viewer};
use crate::youtube::YouTube;

// what an order's one finding is reserved as, so a counterparty that restarts never posts a second
const REPORT: &str = "report";

// searches YouTube for an order's inquiry once, reads the videos it shows, and hands the order what they say
pub struct WriteReport<'a> {
    youtube: &'a dyn YouTube,
    viewer: &'a dyn Viewer,
}

impl<'a> WriteReport<'a> {
    pub fn new(youtube: &'a dyn YouTube, viewer: &'a dyn Viewer) -> Self {
        Self { youtube, viewer }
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
        let written = self.viewer.searches(inquiry).await?;
        let searches = Searches::new(inquiry, &written);

        // a search or a video that fails is passed over, unless all do: then YouTube turns the counterparty away, and
        // the look is tried again
        let mut searched = Vec::new();
        let mut failures = Vec::new();
        for result in
            join_all(searches.queries().iter().map(|query| self.youtube.search(query))).await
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
        let mut videos = Vec::new();
        for result in
            join_all(shortlist.videos().iter().map(|found| self.youtube.watch(found))).await
        {
            match result {
                Ok(Some(video)) => videos.push(video),
                // no captions to read
                Ok(None) => {}
                Err(error) => failures.push(error),
            }
        }
        if videos.is_empty()
            && let Some(error) = failures.pop()
        {
            return Err(error.into());
        }

        for error in &failures {
            warn!(order = %order.id(), %error, "passed over on YouTube");
        }

        // with nothing to read, each question stands without a claim: that nothing was found is an answer too
        let watched = Watched::new(videos);
        let report = match watched.is_empty() {
            true => Report::new(inquiry, &[], &watched).map_err(ViewError::from)?,
            false => self.viewer.report(inquiry, &watched).await?,
        };

        let parcel = Parcel::report(&report, OffsetDateTime::now_utc());
        courier.deliver(REPORT, &parcel).await?;

        info!(
            order = %order.id(),
            searches = searches.queries().len(),
            shortlisted = shortlist.videos().len(),
            watched = watched.videos().len(),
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
    use crate::testing::{FakeViewer, FakeYouTube};

    #[tokio::test]
    async fn an_order_gets_one_report_on_the_videos_its_searches_show_however_often_the_counterparty_starts_over()
     {
        let broker = FakeBroker::new();
        let youtube = FakeYouTube::new();
        let viewer = FakeViewer::new();
        let questions = ["Was it recalled?", "What breaks?"].map(str::to_owned);
        let order = OpenOrder::new(order(1, "{}"), Inquiry::new("Big stroller", &questions));
        let look = WriteReport::new(&youtube, &viewer);

        for _ in 0..2 {
            let courier = Courier::assigned(&broker, order.id()).await.unwrap();
            let again = look.look(&order, &mut (), &courier).await.unwrap();

            assert!(matches!(again, Again::Never));
        }

        let uploads = broker.uploads.lock().await;
        let report = serde_json::from_slice::<Value>(uploads[0].2.bytes()).unwrap();

        assert_eq!(*viewer.reported.lock().await, 1);
        assert_eq!(uploads.len(), 1);
        assert_eq!(
            *youtube.searched.lock().await,
            ["Big stroller", "Big stroller recall"]
        );
        assert_eq!(
            report["answers"][0]["claims"][0],
            serde_json::json!({
                "says": "The wheel squeaks.",
                "who": "an owner, John Doe",
                "when": "Aug 2024",
                "url": "https://www.youtube.com/watch?v=AAAAAAAAAA1&t=252s",
            })
        );
    }

    #[tokio::test]
    async fn a_look_is_tried_again_while_youtube_turns_every_search_away() {
        let broker = FakeBroker::new();
        let youtube = FakeYouTube::turning_away();
        let viewer = FakeViewer::new();
        let order = OpenOrder::new(
            order(1, "{}"),
            Inquiry::new("Big stroller", &["Was it recalled?".to_owned()]),
        );
        let courier = Courier::assigned(&broker, order.id()).await.unwrap();

        let looked = WriteReport::new(&youtube, &viewer).look(&order, &mut (), &courier).await;

        assert_eq!(
            looked.err().map(|error| error.to_string()),
            Some("YouTube: Sign in to confirm you're not a bot".to_owned())
        );
        assert_eq!(*viewer.reported.lock().await, 0);
        assert!(broker.uploads.lock().await.is_empty());
    }
}
