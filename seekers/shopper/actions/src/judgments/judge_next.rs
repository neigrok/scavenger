use seeker::port::BrokerError;
use shopper_domain::judgment::Judgment;
use shopper_domain::request::Request;
use tracing::warn;

use crate::findings::Findings;
use crate::judge::{Case, Judge, JudgeError};
use crate::repositories::{JudgmentRepository, PutError, RequestRepository, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum JudgeNextError {
    #[error(transparent)]
    Broker(#[from] BrokerError),
    #[error(transparent)]
    Judge(#[from] JudgeError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Judged {
    Nothing,
    Judged(Judgment),
    // its request was revised, or its item pressed or seen again, while the judge read it: it is read again
    ChangedMeanwhile,
    // it can't be judged as it was seen: its next sighting is judged instead
    PassedOver { judgment: Judgment, why: String },
}

// has the judge read the item that has waited longest on a request that is searching, knowing every item that fit
// before it
pub struct JudgeNext<'a> {
    requests: &'a dyn RequestRepository,
    judgments: &'a dyn JudgmentRepository,
    findings: Findings<'a>,
    judge: &'a dyn Judge,
}

impl<'a> JudgeNext<'a> {
    pub fn new(
        requests: &'a dyn RequestRepository,
        judgments: &'a dyn JudgmentRepository,
        findings: Findings<'a>,
        judge: &'a dyn Judge,
    ) -> Self {
        Self {
            requests,
            judgments,
            findings,
            judge,
        }
    }

    pub async fn run(&self) -> Result<Judged, JudgeNextError> {
        let searching = self.requests.searching().await?;
        let searching_ids = searching.iter().map(Request::id).collect::<Vec<_>>();

        let Some(judgment) = self.judgments.next_to_judge(&searching_ids).await? else {
            return Ok(Judged::Nothing);
        };
        let Some(request) = searching.iter().find(|request| request.id() == judgment.request())
        else {
            unreachable!("only the requests asked about have their items judged");
        };

        let text = match self.findings.text(judgment.sighting().place()).await {
            Ok(Some(text)) => text,
            Ok(None) => return self.pass_over(judgment, "the broker no longer has it").await,
            Err(error) if error.is_outage() => return Err(error.into()),
            Err(error) => return self.pass_over(judgment, &error.to_string()).await,
        };
        let earlier = match judgment.changed_from() {
            Some(place) => match self.findings.text(place).await {
                Ok(earlier) => earlier,
                Err(error) if error.is_outage() => return Err(error.into()),
                Err(error) => {
                    warn!(item = %judgment.item(), %error, "a change is judged without the text from before it");
                    None
                }
            },
            None => None,
        };

        let standing = self.judgments.on_requests(&[request.id()]).await?;
        let case = Case::new(
            request,
            standing.examples(request.id()),
            standing.fitting(request.id(), judgment.item()),
            judgment.sighting().title(),
            &text,
            earlier.as_deref(),
        );
        let opinion = match self.judge.judge(&case).await {
            Ok(opinion) => opinion,
            Err(error @ JudgeError::Unavailable { .. }) => return Err(error.into()),
            Err(error @ JudgeError::Unusable { .. }) => {
                return self.pass_over(judgment, &error.to_string()).await;
            }
        };

        let revision_now = self.requests.by_id(request.id()).await?.as_ref().map(Request::revision);
        if revision_now != Some(request.revision()) {
            return Ok(Judged::ChangedMeanwhile);
        }

        let judged = judgment.judged(opinion, request.revision());
        match self.judgments.put(&judged).await {
            Ok(()) => Ok(Judged::Judged(judged)),
            Err(PutError::Outdated(_)) => Ok(Judged::ChangedMeanwhile),
            Err(PutError::Store(error)) => Err(error.into()),
        }
    }

    async fn pass_over(&self, judgment: Judgment, why: &str) -> Result<Judged, JudgeNextError> {
        let judgment = judgment.passed_over();

        match self.judgments.put(&judgment).await {
            Ok(()) => Ok(Judged::PassedOver {
                judgment,
                why: why.to_owned(),
            }),
            Err(PutError::Outdated(_)) => Ok(Judged::ChangedMeanwhile),
            Err(PutError::Store(error)) => Err(error.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use async_trait::async_trait;
    use seeker::ids::{ClientId, OrderId, ScheduleId, Seq};
    use seeker::port::Connection;
    use seeker::testing::{FakeBroker, FakeFinding};
    use shopper_domain::judgment::{Opinion, Reading, Ruling};
    use shopper_domain::message::MessageNumber;
    use shopper_domain::people::TelegramId;
    use shopper_domain::request::{Change, RequestId, Terms, TurnId};
    use shopper_domain::sighting::ItemId;
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;
    use crate::requests::change_request::ChangeRequest;
    use crate::sightings::take_sighting::TakeSighting;
    use crate::testing::{FakeJudge, FakeJudgments, FakeRequests};

    fn fake_broker() -> FakeBroker {
        let broker_url = "http://broker.test/".parse().unwrap();
        let shopper = ClientId::new("shopper".to_owned());

        FakeBroker::new(Connection::new(broker_url, shopper), Vec::new())
    }

    // the n-th finding of a request, posted and taken n minutes in
    async fn deliver(
        n: u64,
        reference: &str,
        text: &str,
        request: RequestId,
        broker: &FakeBroker,
        take_sighting: &TakeSighting<'_>,
    ) {
        let order = OrderId::new(Uuid::from_u128(1));
        let series = ScheduleId::new(request.uuid());
        let finding = FakeFinding::new("big-shop", order, n, &format!("Sofa {n}"))
            .with_series(series)
            .with_reference(reference)
            .with_file("page.html", "page", "a page nobody reads")
            .with_file("record.json", "record", text);
        broker.post(&finding).await;

        let seen_at = datetime!(2026-01-05 10:00 UTC) + time::Duration::minutes(n as i64);
        let posted = finding.posted().finding(Seq::new(n));
        take_sighting.run(&posted, Some(series), seen_at).await.unwrap();
    }

    #[tokio::test]
    async fn items_are_judged_oldest_first_knowing_the_fits_before_and_one_that_cant_be_read_lets_the_others_pass()
     {
        let john = TelegramId::new(100);
        let turn = TurnId::new(TelegramId::new(1), john, MessageNumber::new(8));
        let sofa = Request::new(turn.request(1), john, Terms::new(r#"{"want":"sofa"}"#), "");
        let broker = fake_broker();
        let requests = FakeRequests::new();
        let judgments = FakeJudgments::new();
        let take_sighting = TakeSighting::new(&requests, &judgments);
        requests.add(&sofa).await.unwrap();

        deliver(1, "sofa-1", "500 AED", sofa.id(), &broker, &take_sighting).await;
        deliver(
            2,
            "sofa-2",
            "unreadable",
            sofa.id(),
            &broker,
            &take_sighting,
        )
        .await;
        deliver(
            3,
            "sofa-3",
            "500 AED, again",
            sofa.id(),
            &broker,
            &take_sighting,
        )
        .await;

        let first = ItemId::referenced("big-shop", "sofa-1");
        let judge = FakeJudge::new(vec![
            Err(JudgeError::Unavailable {
                reason: "the model is away".to_owned(),
            }),
            Ok(Opinion::new(
                Ruling::Fits,
                "Grey, as you asked",
                None,
                "3 seats",
            )),
            Err(JudgeError::Unusable {
                reason: "it answered in verse".to_owned(),
            }),
            Ok(Opinion::new(
                Ruling::Repeats(first),
                "The same sofa",
                None,
                "3 seats",
            )),
            Ok(Opinion::new(
                Ruling::Fits,
                "Still grey",
                Some("Down to 400 AED"),
                "3 seats",
            )),
        ]);
        let judge_next = JudgeNext::new(&requests, &judgments, Findings::new(&broker), &judge);

        let away = judge_next.run().await.map_err(|error| error.to_string());
        for _ in 0..3 {
            judge_next.run().await.unwrap();
        }
        deliver(4, "sofa-1", "400 AED", sofa.id(), &broker, &take_sighting).await;
        judge_next.run().await.unwrap();
        let idle = judge_next.run().await.unwrap();

        let standing = judgments.all().await;
        let standing = standing
            .iter()
            .map(|judgment| {
                let opinion = judgment.verdict().map(|verdict| verdict.opinion());
                let reason = opinion.map(Opinion::reason);
                format!(
                    "{}: {:?}, {reason:?}, {:?}",
                    judgment.sighting().title(),
                    judgment.reading(),
                    judgment.showing()
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            away,
            Err("the judge can't be asked: the model is away".to_owned())
        );
        assert_eq!(idle, Judged::Nothing);
        assert_eq!(
            judge.given().await,
            [
                r#"Sofa 1 reads "500 AED", before None; fitting [], pressed []"#,
                r#"Sofa 1 reads "500 AED", before None; fitting [], pressed []"#,
                r#"Sofa 2 reads "unreadable", before None; fitting ["Sofa 1"], pressed []"#,
                r#"Sofa 3 reads "500 AED, again", before None; fitting ["Sofa 1"], pressed []"#,
                r#"Sofa 4 reads "400 AED", before Some("500 AED"); fitting [], pressed []"#,
            ]
        );
        assert_eq!(
            standing,
            [
                r#"Sofa 4: Done, Some("Still grey"), Due"#,
                "Sofa 2: Done, None, Never",
                r#"Sofa 3: Done, Some("The same sofa"), Never"#,
            ]
        );
    }

    // revises the request while it reads the item
    struct OutrunJudge<'a> {
        person: TelegramId,
        requests: &'a FakeRequests,
    }

    #[async_trait]
    impl Judge for OutrunJudge<'_> {
        async fn judge(&self, case: &Case<'_>) -> Result<Opinion, JudgeError> {
            let notes = Change::Revise {
                terms: None,
                notes: Some("No leather".to_owned()),
            };
            let change = ChangeRequest::new(self.requests);
            change.run(self.person, case.request().id(), &notes).await.unwrap();

            let said = format!("Read at revision {}", case.request().revision());
            Ok(Opinion::new(Ruling::Fits, &said, None, "3 seats"))
        }
    }

    #[tokio::test]
    async fn an_item_whose_request_was_revised_or_which_was_pressed_while_it_was_read_is_read_again_or_left()
     {
        let john = TelegramId::new(100);
        let turn = TurnId::new(TelegramId::new(1), john, MessageNumber::new(8));
        let sofa = Request::new(turn.request(1), john, Terms::new(r#"{"want":"sofa"}"#), "");
        let broker = fake_broker();
        let requests = FakeRequests::new();
        let judgments = FakeJudgments::new();
        requests.add(&sofa).await.unwrap();
        let take_sighting = TakeSighting::new(&requests, &judgments);
        deliver(1, "sofa-1", "leather", sofa.id(), &broker, &take_sighting).await;

        let judge = OutrunJudge {
            person: john,
            requests: &requests,
        };
        let judge_next = JudgeNext::new(&requests, &judgments, Findings::new(&broker), &judge);
        let revised = judge_next.run().await.unwrap();
        let still_waiting = judgments.all().await[0].reading();

        // the same notes again change nothing, so this time the judge is outrun by a press alone
        let waiting = judgments.all().await.remove(0);
        judgments.put_before_next(waiting.marked(shopper_domain::judgment::Mark::Disliked)).await;
        let pressed = judge_next.run().await.unwrap();
        let left = judge_next.run().await.unwrap();

        assert_eq!(
            [revised, pressed, left],
            [
                Judged::ChangedMeanwhile,
                Judged::ChangedMeanwhile,
                Judged::Nothing
            ]
        );
        assert_eq!(still_waiting, Reading::Waiting);
        assert_eq!(judgments.all().await[0].verdict(), None);
    }

    #[tokio::test]
    async fn an_item_whose_finding_is_gone_is_passed_over_and_none_is_read_while_its_request_is_paused_or_ended()
     {
        let john = TelegramId::new(100);
        let turn = TurnId::new(TelegramId::new(1), john, MessageNumber::new(8));
        let sofa = Request::new(turn.request(1), john, Terms::new(r#"{"want":"sofa"}"#), "");
        let broker = fake_broker();
        let requests = FakeRequests::new();
        let judgments = FakeJudgments::new();
        requests.add(&sofa).await.unwrap();
        let take_sighting = TakeSighting::new(&requests, &judgments);
        deliver(1, "sofa-1", "500 AED", sofa.id(), &broker, &take_sighting).await;
        deliver(2, "sofa-2", "600 AED", sofa.id(), &broker, &take_sighting).await;
        deliver(3, "sofa-3", "700 AED", sofa.id(), &broker, &take_sighting).await;

        let judge = FakeJudge::new(Vec::new());
        let judge_next = JudgeNext::new(&requests, &judgments, Findings::new(&broker), &judge);
        broker.lose_database().await;
        let gone = judge_next.run().await.unwrap();

        // the second waits out the pause, and the third is never read
        let change_request = ChangeRequest::new(&requests);
        change_request.run(john, sofa.id(), &Change::Pause).await.unwrap();
        let paused = judge_next.run().await.unwrap();
        change_request.run(john, sofa.id(), &Change::Resume).await.unwrap();
        let resumed = judge_next.run().await.unwrap();
        change_request.run(john, sofa.id(), &Change::End).await.unwrap();
        let ended = judge_next.run().await.unwrap();

        let came_to = [gone, paused, resumed, ended].map(|judged| match judged {
            Judged::PassedOver { judgment, why } => {
                format!("{}: {why}", judgment.sighting().title())
            }
            Judged::Nothing => "nothing".to_owned(),
            Judged::Judged(_) | Judged::ChangedMeanwhile => "read".to_owned(),
        });
        assert_eq!(
            came_to,
            [
                "Sofa 1: the broker no longer has it",
                "nothing",
                "Sofa 2: the broker no longer has it",
                "nothing",
            ]
        );
    }
}
