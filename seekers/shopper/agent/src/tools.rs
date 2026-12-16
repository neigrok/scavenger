use std::sync::atomic::{AtomicU32, Ordering};

use async_trait::async_trait;
use llm::conversation::{Tool, ToolCall, ToolOutcome, Toolbox};
use seeker::finders::FinderState;
use seeker::port::{Broker, BrokerError, Window};
use serde_json::json;
use shopper_actions::agent::Briefing;
use shopper_actions::repositories::{JudgmentRepository, RequestRepository, StoreError};
use shopper_actions::requests::change_request::{ChangeRequest, ChangeRequestError};
use shopper_actions::requests::request_status::{RequestStatus, RequestStatusError};
use shopper_actions::requests::start_request::{Start, StartRequest};
use shopper_domain::people::TelegramId;
use shopper_domain::request::{Change, Request, RequestId, TurnId};
use tracing::warn;
use uuid::Uuid;

use crate::wire::{
    FinderOut, FindersOut, RequestIdIn, RequestOut, ReviseRequestIn, StartRequestIn,
    StartedBeforeOut, StatusOut,
};

// what the agent may do, the same for everyone; each turn gets a toolbox of its own, for its person alone
pub struct ShopperTools<'a> {
    bot: TelegramId,
    requests: &'a dyn RequestRepository,
    judgments: &'a dyn JudgmentRepository,
    broker: &'a dyn Broker,
    tools: Vec<Tool>,
}

impl<'a> ShopperTools<'a> {
    pub fn new(
        bot: TelegramId,
        requests: &'a dyn RequestRepository,
        judgments: &'a dyn JudgmentRepository,
        broker: &'a dyn Broker,
    ) -> Self {
        let tools = vec![
            Tool::new(
                "list_finders",
                "Lists the finders registered with the broker. Each finder looks in one place, a website or a \
                 set of Telegram chats, for what an order asks, and its title and description say where and \
                 for what. What they cover is all you can look for.",
                json!({ "type": "object", "properties": {}, "additionalProperties": false }),
            ),
            Tool::new(
                "start_request",
                "Starts a request: the finders look for its terms at once and then again every day, until it is \
                 paused or ended. One request is one thing wanted. Call it only for what the person's newest \
                 messages ask for or say yes to: a want from earlier in the chat is offered first.",
                StartRequestIn::schema(),
            ),
            Tool::new(
                "revise_request",
                "Replaces a request's terms, its notes or both; what you leave out stays as it is. Terms are \
                 replaced whole, so give all of them, not only what changed. New terms are looked for at once, \
                 in place of the old; a paused request's once it is resumed.",
                ReviseRequestIn::schema(),
            ),
            Tool::new(
                "pause_request",
                "Pauses a request: no new order goes out for it until it is resumed. The latest one runs out by \
                 itself within days, so some things may still be found and sent to them.",
                RequestIdIn::schema(),
            ),
            Tool::new(
                "resume_request",
                "Resumes a paused request, which is looked for again at once.",
                RequestIdIn::schema(),
            ),
            Tool::new(
                "end_request",
                "Ends a request for good: it can't be resumed or revised after, and nothing more found for it is \
                 sent to them.",
                RequestIdIn::schema(),
            ),
            Tool::new(
                "request_status",
                "Tells how a request is doing: its terms and state, how the things found for it stand, and its \
                 latest order, with the terms that order was sent with, and each finder's answer, yes or no with \
                 a reason, and how many findings it has posted. What you start or change in this turn goes out after it, so until then the \
                 latest order, if there is one, is from before.",
                RequestIdIn::schema(),
            ),
        ];

        Self {
            bot,
            requests,
            judgments,
            broker,
            tools,
        }
    }

    pub fn for_turn(&self, briefing: &Briefing<'_>) -> TurnTools<'_> {
        let person = briefing.person().telegram();

        TurnTools {
            person,
            turn: TurnId::new(self.bot, person, briefing.first()),
            started: AtomicU32::new(0),
            requests: self.requests,
            judgments: self.judgments,
            broker: self.broker,
            tools: &self.tools,
        }
    }
}

// one turn's tools: they reach its person's requests alone, and name what it starts by the turn
pub struct TurnTools<'a> {
    person: TelegramId,
    turn: TurnId,
    started: AtomicU32,
    requests: &'a dyn RequestRepository,
    judgments: &'a dyn JudgmentRepository,
    broker: &'a dyn Broker,
    tools: &'a [Tool],
}

#[derive(Debug, thiserror::Error)]
enum ToolError {
    #[error("there is no tool called {0}")]
    Unknown(String),
    #[error("the call can't be read: {0}")]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Change(#[from] ChangeRequestError),
    #[error(transparent)]
    Status(#[from] RequestStatusError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Broker(#[from] BrokerError),
}

impl TurnTools<'_> {
    async fn run(&self, call: &ToolCall) -> Result<String, ToolError> {
        let input = call.input().get();

        match call.name() {
            "list_finders" => {
                let listed =
                    self.broker.finders(Some(FinderState::Registered), Window::new(0, 100)).await?;
                let finders = FindersOut {
                    finders: listed.items().iter().map(FinderOut::from).collect(),
                    total: listed.total(),
                };

                Ok(serde_json::to_string(&finders)?)
            }
            "start_request" => {
                let start = serde_json::from_str::<StartRequestIn>(input)?;
                let terms = start.terms.terms()?;
                let nth = self.started.fetch_add(1, Ordering::Relaxed) + 1;
                let request =
                    Request::new(self.turn.request(nth), self.person, terms, &start.notes);

                match StartRequest::new(self.requests).run(&request).await? {
                    Start::New(request) => {
                        let started = RequestOut::try_from(&request)?;

                        Ok(serde_json::to_string(&started)?)
                    }
                    Start::Before(request) => {
                        let started = RequestOut::try_from(&request)?;
                        let started_before = StartedBeforeOut {
                            started_before: started,
                            why: "This turn was cut off and is taken again. It had started this request, \
                                  which stands as shown, and nothing new was started. If you meant another, \
                                  call start_request again.",
                        };

                        Ok(serde_json::to_string(&started_before)?)
                    }
                }
            }
            "revise_request" => {
                let revise = serde_json::from_str::<ReviseRequestIn>(input)?;
                let terms = revise.terms.map(|terms| terms.terms()).transpose()?;
                let notes = revise.notes;

                self.change(revise.id, &Change::Revise { terms, notes }).await
            }
            "pause_request" => {
                let paused = serde_json::from_str::<RequestIdIn>(input)?;

                self.change(paused.id, &Change::Pause).await
            }
            "resume_request" => {
                let resumed = serde_json::from_str::<RequestIdIn>(input)?;

                self.change(resumed.id, &Change::Resume).await
            }
            "end_request" => {
                let ended = serde_json::from_str::<RequestIdIn>(input)?;

                self.change(ended.id, &Change::End).await
            }
            "request_status" => {
                let asked = serde_json::from_str::<RequestIdIn>(input)?;
                let status = RequestStatus::new(self.requests, self.judgments, self.broker)
                    .run(self.person, RequestId::new(asked.id))
                    .await?;

                let status = StatusOut::try_from(&status)?;

                Ok(serde_json::to_string(&status)?)
            }
            unknown => Err(ToolError::Unknown(unknown.to_owned())),
        }
    }

    async fn change(&self, id: Uuid, change: &Change) -> Result<String, ToolError> {
        let changed =
            ChangeRequest::new(self.requests).run(self.person, RequestId::new(id), change).await?;
        let changed = RequestOut::try_from(&changed)?;

        Ok(serde_json::to_string(&changed)?)
    }
}

#[async_trait]
impl Toolbox for TurnTools<'_> {
    fn tools(&self) -> &[Tool] {
        self.tools
    }

    async fn answer(&self, call: &ToolCall) -> ToolOutcome {
        match self.run(call).await {
            Ok(answer) => ToolOutcome::Done(answer),
            Err(error) => {
                match &error {
                    // why it can't be read may quote the person's words
                    ToolError::Json(_) => warn!(tool = call.name(), "a tool's call can't be read"),
                    ToolError::Unknown(_)
                    | ToolError::Change(_)
                    | ToolError::Status(_)
                    | ToolError::Store(_)
                    | ToolError::Broker(_) => {
                        warn!(tool = call.name(), %error, "a tool's call failed");
                    }
                }

                ToolOutcome::Failed(error.to_string())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use seeker::finders::Finder;
    use seeker::ids::ClientId;
    use seeker::orders::{Answer, Answered};
    use seeker::port::Connection;
    use seeker::testing::FakeBroker;
    use serde_json::value::RawValue;
    use shopper_actions::requests::send_request::{Cadence, SendRequest};
    use shopper_actions::testing::{FakeJudgments, FakeRequests};
    use shopper_domain::judgment::{Judgment, Judgments, Opinion, Ruling};
    use shopper_domain::message::MessageNumber;
    use shopper_domain::people::Person;
    use shopper_domain::sighting::{FindingPlace, ItemId, Sighting, TextDigest};
    use time::macros::datetime;

    use super::*;

    async fn outcome(tools: &TurnTools<'_>, name: &str, input: &str) -> String {
        let input = RawValue::from_string(input.to_owned()).unwrap();

        match tools.answer(&ToolCall::new("call-1", name, input)).await {
            ToolOutcome::Done(answer) => answer,
            ToolOutcome::Failed(reason) => format!("failed: {reason}"),
        }
    }

    #[tokio::test]
    async fn a_request_is_started_followed_and_changed_by_its_persons_tools_alone() {
        let registered_at = datetime!(2026-01-01 9:00 UTC);
        let shop = Finder::new(
            ClientId::new("big-shop".to_owned()),
            "Big shop".to_owned(),
            Some("Cars in Dubai".to_owned()),
            registered_at,
            FinderState::Registered,
        );
        let market = Finder::new(
            ClientId::new("small-market".to_owned()),
            "Small market".to_owned(),
            None,
            registered_at,
            FinderState::Registered,
        );
        let only_cars = Answered::new(Answer::No, Some("Only cars here".to_owned()), registered_at);
        let connection = Connection::new(
            "http://broker.test/".parse().unwrap(),
            ClientId::new("shopper".to_owned()),
        );
        let broker = FakeBroker::new(connection, vec![(shop, Some(only_cars)), (market, None)]);
        let requests = FakeRequests::new();
        let judgments = FakeJudgments::new();
        let shopper = ShopperTools::new(TelegramId::new(1), &requests, &judgments, &broker);

        let john = Person::new("John Doe", TelegramId::new(100));
        let none = Judgments::default();
        let jane = Person::new("Jane Doe", TelegramId::new(200));
        let johns_turn = Briefing::new(&john, Vec::new(), MessageNumber::new(8), &[], &none, &[]);
        let janes_turn = Briefing::new(&jane, Vec::new(), MessageNumber::new(8), &[], &none, &[]);
        let johns = shopper.for_turn(&johns_turn);
        let taken_again = shopper.for_turn(&johns_turn);
        let janes = shopper.for_turn(&janes_turn);

        let finders = outcome(&johns, "list_finders", "{}").await;
        let wordless = outcome(&johns, "start_request", r#"{"terms":{"location":"Dubai"}}"#).await;
        let sofa = r#"{"notes":"No leather","terms":{"location":"Dubai","want":"sofa"}}"#;
        let started = outcome(&johns, "start_request", sofa).await;
        let started_again = outcome(&taken_again, "start_request", sofa).await;

        let request = requests.owed().await.unwrap().remove(0);
        let only_id = format!(r#"{{"id":"{}"}}"#, request.id());
        let before_it_is_sent = outcome(&johns, "request_status", &only_id).await;
        let cadence = Cadence::new("0 6 * * *", "P2D");
        let send = SendRequest::new(&requests, &broker, &cadence);
        send.run(john.telegram(), request.id()).await.unwrap();
        let once_sent = outcome(&johns, "request_status", &only_id).await;

        // two sofas found: one fits, the other is still to be read
        for n in 1..=2 {
            let place = FindingPlace::new(Uuid::from_u128(1), n);
            let title = format!("Sofa {n}");
            let sighting = Sighting::new(
                ItemId::unreferenced(place),
                place,
                registered_at,
                &title,
                None,
                TextDigest::new("a sofa"),
            );
            let found = Judgment::new(request.id(), sighting);
            let fits = Opinion::new(Ruling::Fits, "Grey, as you asked", None, "3 seats");
            let found = if n == 1 { found.judged(fits, 1) } else { found };
            judgments.add(&found).await.unwrap();
        }

        let grey = format!(
            r#"{{"id":"{}","terms":{{"want":"grey sofa","constraints":[{{"key":"price","op":"lte","value":500}}]}}}}"#,
            request.id()
        );
        let revised = outcome(&johns, "revise_request", &grey).await;
        let after_the_change = outcome(&johns, "request_status", &only_id).await;
        let paused = outcome(&johns, "pause_request", &only_id).await;
        let resumed = outcome(&johns, "resume_request", &only_id).await;
        let not_hers = outcome(&janes, "end_request", &only_id).await;
        let ended = outcome(&johns, "end_request", &only_id).await;
        let unknown = outcome(&johns, "buy_it", "{}").await;

        let id = request.id();
        let owed = "kept, and goes to the broker by itself, usually once your turn ends";
        let sofa_terms = r#"{"want":"sofa","location":"Dubai"}"#;
        let grey_terms =
            r#"{"want":"grey sofa","constraints":[{"key":"price","op":"lte","value":500}]}"#;
        let sofa_out = |latest_change: &str, found: &str| {
            format!(
                r#"{{"id":"{id}","state":"searching","revision":1,"terms":{sofa_terms},"notes":"No leather","latest_change":"{latest_change}"{found}}}"#
            )
        };
        let grey_out = |state: &str, found: &str| {
            format!(
                r#"{{"id":"{id}","state":"{state}","revision":2,"terms":{grey_terms},"notes":"No leather","latest_change":"{owed}"{found}}}"#
            )
        };
        let nothing_found = r#","found":"nothing yet""#;
        let two_found = r#","found":"2 things: 1 fit, 1 are still to be read; 1 of them were read before the latest change to this request, and are read again once a finder posts them again""#;
        assert_eq!(
            finders,
            r#"{"finders":[{"id":"big-shop","title":"Big shop","description":"Cars in Dubai"},{"id":"small-market","title":"Small market"}],"total":2}"#
        );
        assert_eq!(
            wordless,
            "failed: the call can't be read: missing field `want` at line 1 column 29"
        );
        assert_eq!(
            [&started, &started_again],
            [&sofa_out(owed, ""), &sofa_out(owed, "")]
        );
        assert_eq!(
            before_it_is_sent,
            format!(
                r#"{{"request":{},"latest_order":null}}"#,
                sofa_out(owed, nothing_found)
            )
        );
        let sofa_order = format!(
            r#"{{"terms":{sofa_terms},"published_at":"2026-01-01T10:00:00Z","state":"active","finders":[{{"finder":"big-shop","answer":"no","reason":"Only cars here","findings":0}},{{"finder":"small-market","answer":"none yet","findings":0}}]}}"#
        );
        assert_eq!(
            once_sent,
            format!(
                r#"{{"request":{},"latest_order":{sofa_order}}}"#,
                sofa_out("the broker has it", nothing_found)
            )
        );
        assert_eq!(revised, grey_out("searching", ""));
        assert_eq!(
            after_the_change,
            format!(
                r#"{{"request":{},"latest_order":{sofa_order}}}"#,
                grey_out("searching", two_found)
            )
        );
        assert_eq!(paused, grey_out("paused", ""));
        assert_eq!(resumed, grey_out("searching", ""));
        assert_eq!(not_hers, format!("failed: this person has no request {id}"));
        assert_eq!(ended, grey_out("ended", ""));
        assert_eq!(unknown, "failed: there is no tool called buy_it");
    }

    #[tokio::test]
    async fn a_turn_taken_again_meets_what_it_started_before_and_starts_another_next() {
        let connection = Connection::new(
            "http://broker.test/".parse().unwrap(),
            ClientId::new("shopper".to_owned()),
        );
        let broker = FakeBroker::new(connection, Vec::new());
        let requests = FakeRequests::new();
        let judgments = FakeJudgments::new();
        let shopper = ShopperTools::new(TelegramId::new(1), &requests, &judgments, &broker);
        let john = Person::new("John Doe", TelegramId::new(100));
        let none = Judgments::default();
        let turn = Briefing::new(&john, Vec::new(), MessageNumber::new(8), &[], &none, &[]);

        let cut_off = shopper.for_turn(&turn);
        outcome(&cut_off, "start_request", r#"{"terms":{"want":"sofa"}}"#).await;
        let taken_again = shopper.for_turn(&turn);
        let bike = r#"{"terms":{"want":"bike"}}"#;
        let met = outcome(&taken_again, "start_request", bike).await;
        let started = outcome(&taken_again, "start_request", bike).await;

        let kept = requests.live(john.telegram()).await.unwrap();
        let wants = kept.iter().map(|request| request.terms().json()).collect::<Vec<_>>();
        assert!(met.starts_with(r#"{"started_before":{"id":"#), "{met}");
        assert!(started.contains(r#""terms":{"want":"bike"}"#), "{started}");
        assert_eq!(wants, [r#"{"want":"sofa"}"#, r#"{"want":"bike"}"#]);
    }
}
