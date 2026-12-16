use seeker::findings::Finding;
use seeker::ids::ScheduleId;
use shopper_domain::judgment::{Judgment, Reading};
use shopper_domain::request::{RequestId, RequestState};
use shopper_domain::sighting::{FindingPlace, ItemId, Sighting};
use time::OffsetDateTime;

use crate::findings::Findings;
use crate::repositories::{JudgmentRepository, PutError, RequestRepository, StoreError};

// what a finding came to
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    // its item waits for the judge
    ToJudge,
    // its item was judged already, and nothing about it or its request is new
    KnownAlready,
    // on no request of the shopper's, or on one that has ended
    PassedOver,
}

// takes a finding on one of the shopper's requests as its item seen once, however often the log tells of it
pub struct TakeSighting<'a> {
    requests: &'a dyn RequestRepository,
    judgments: &'a dyn JudgmentRepository,
}

impl<'a> TakeSighting<'a> {
    pub fn new(requests: &'a dyn RequestRepository, judgments: &'a dyn JudgmentRepository) -> Self {
        Self {
            requests,
            judgments,
        }
    }

    pub async fn run(
        &self,
        finding: &Finding,
        series: Option<ScheduleId>,
        seen_at: OffsetDateTime,
    ) -> Result<Taken, StoreError> {
        let Some(series) = series else {
            return Ok(Taken::PassedOver);
        };
        let Some(request) = self.requests.by_id(RequestId::new(series.uuid())).await? else {
            return Ok(Taken::PassedOver);
        };
        if request.state() == RequestState::Ended {
            return Ok(Taken::PassedOver);
        }

        let envelope = finding.envelope();
        let place = FindingPlace::new(finding.order_id().uuid(), finding.n());
        let item = match envelope.reference() {
            Some(reference) => ItemId::referenced(finding.holder().as_str(), reference),
            None => ItemId::unreferenced(place),
        };
        let sighting = Sighting::new(
            item,
            place,
            seen_at,
            envelope.title(),
            envelope.web_url(),
            Findings::digest(finding),
        );

        loop {
            let Some(judgment) = self.judgments.find(request.id(), item).await? else {
                self.judgments.add(&Judgment::new(request.id(), sighting)).await?;
                return Ok(Taken::ToJudge);
            };

            let seen = judgment.clone().seen(sighting.clone(), request.revision());
            if seen != judgment {
                match self.judgments.put(&seen).await {
                    Ok(()) => {}
                    // it was judged or pressed in between: the sighting is taken by the judgment as it is now
                    Err(PutError::Outdated(_)) => continue,
                    Err(PutError::Store(error)) => return Err(error),
                }
            }

            return match seen.reading() {
                Reading::Waiting => Ok(Taken::ToJudge),
                Reading::Done => Ok(Taken::KnownAlready),
            };
        }
    }
}
