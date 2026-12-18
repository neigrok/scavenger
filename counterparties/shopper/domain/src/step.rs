use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::errand::ErrandId;
use crate::people::TelegramId;
use crate::search::OrderId;

// what an errand needs done outside itself: for which of its orders, or for which round of research or of choosing at which
// revision of its goal
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Work {
    Ask(OrderId),
    Cancel(OrderId),
    Research { revision: u32, round: u32 },
    Sift { revision: u32, round: u32 },
    Compare { revision: u32, round: u32 },
    Answer { revision: u32, round: u32 },
}

// work that waits on the same thing, and has workers of its own
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lane {
    Broker,
    Models,
    Chat,
}

impl Work {
    pub fn name(self) -> &'static str {
        match self {
            Work::Ask(_) => "ask",
            Work::Cancel(_) => "cancel",
            Work::Research { .. } => "research",
            Work::Sift { .. } => "sift",
            Work::Compare { .. } => "compare",
            Work::Answer { .. } => "answer",
        }
    }

    pub fn lane(self) -> Lane {
        match self {
            Work::Ask(_) | Work::Cancel(_) => Lane::Broker,
            Work::Research { .. } | Work::Sift { .. } | Work::Compare { .. } => Lane::Models,
            Work::Answer { .. } => Lane::Chat,
        }
    }
}

// a step's id is made from what it is for, so a need worked out again is the step it was before
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StepId(Uuid);

impl StepId {
    pub fn new(errand: ErrandId, work: Work) -> Self {
        // the first round's steps keep the names they had before there were rounds
        let in_round = |round: u32| match round {
            0 => String::new(),
            round => format!("/{round}"),
        };
        let name = match work {
            Work::Ask(order) => return Self::asking(order),
            Work::Cancel(order) => format!("cancel/{}", order.uuid()),
            Work::Research { revision, round } => format!("research/{revision}/{round}"),
            Work::Sift { revision, round } => format!("sift/{revision}{}", in_round(round)),
            Work::Compare { revision, round } => format!("compare/{revision}{}", in_round(round)),
            Work::Answer { revision, round } => format!("answer/{revision}{}", in_round(round)),
        };

        Self(Uuid::new_v5(&errand.uuid(), name.as_bytes()))
    }

    // an order bears the id of the step that asks for it
    pub fn asking(order: OrderId) -> Self {
        Self(order.uuid())
    }

    pub fn uuid(self) -> Uuid {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepState {
    Due,
    Underway,
    Done,
    Failed,
}

// why a step couldn't be done this time
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Trouble {
    // tried again later, it may work; some say how long to leave them
    #[error("{reason}")]
    Passing {
        reason: String,
        wait: Option<Duration>,
    },
    // tried again, it would fail again
    #[error("{reason}")]
    Lasting { reason: String },
}

// one piece of work for an errand, kept before it is done
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    id: StepId,
    errand: ErrandId,
    person: TelegramId,
    work: Work,
    state: StepState,
    // counts the times it was claimed
    tries: u32,
    // when it may be claimed; for one underway, when it was
    due_at: OffsetDateTime,
    // what went wrong the last time
    trouble: Option<String>,
    // counts its changes, so one made to an older step is refused
    version: u32,
}

impl Step {
    // how long a step that failed is left before each further try
    const WAITS: [Duration; 3] = [
        Duration::seconds(1),
        Duration::seconds(5),
        Duration::seconds(30),
    ];
    // an answer waits for its chat as long as it takes
    const WAIT_FOR_CHAT: Duration = Duration::minutes(1);

    pub fn new(errand: ErrandId, person: TelegramId, work: Work, due_at: OffsetDateTime) -> Self {
        Self {
            id: StepId::new(errand, work),
            errand,
            person,
            work,
            state: StepState::Due,
            tries: 0,
            due_at,
            trouble: None,
            version: 1,
        }
    }

    // a step as it was kept
    pub fn restored(
        self,
        state: StepState,
        tries: u32,
        trouble: Option<String>,
        version: u32,
    ) -> Self {
        Self {
            state,
            tries,
            trouble,
            version,
            ..self
        }
    }

    pub fn claimed(self, now: OffsetDateTime) -> Self {
        Self {
            state: StepState::Underway,
            tries: self.tries + 1,
            due_at: now,
            version: self.version + 1,
            ..self
        }
    }

    // a step underway when the shopper stopped is nobody's now
    pub fn released(self) -> Self {
        Self {
            state: StepState::Due,
            version: self.version + 1,
            ..self
        }
    }

    pub fn done(self) -> Self {
        Self {
            state: StepState::Done,
            version: self.version + 1,
            ..self
        }
    }

    // due again after a while, or failed for good
    pub fn troubled(self, trouble: &Trouble, now: OffsetDateTime) -> Self {
        let tried = self.tries.saturating_sub(1) as usize;
        let again = match trouble {
            Trouble::Lasting { .. } => None,
            Trouble::Passing { wait, .. } => {
                let usual = match (Self::WAITS.get(tried), self.work.lane()) {
                    (Some(usual), _) => Some(*usual),
                    (None, Lane::Chat) => Some(Self::WAIT_FOR_CHAT),
                    (None, Lane::Broker | Lane::Models) => None,
                };

                usual.map(|usual| wait.map_or(usual, |wait| wait.max(usual)))
            }
        };
        let reason = Some(trouble.to_string());

        match again {
            Some(wait) => Self {
                state: StepState::Due,
                due_at: now + wait,
                trouble: reason,
                version: self.version + 1,
                ..self
            },
            None => Self {
                state: StepState::Failed,
                trouble: reason,
                version: self.version + 1,
                ..self
            },
        }
    }

    pub fn id(&self) -> StepId {
        self.id
    }

    pub fn errand(&self) -> ErrandId {
        self.errand
    }

    pub fn person(&self) -> TelegramId {
        self.person
    }

    pub fn work(&self) -> Work {
        self.work
    }

    pub fn state(&self) -> StepState {
        self.state
    }

    pub fn tries(&self) -> u32 {
        self.tries
    }

    pub fn due_at(&self) -> OffsetDateTime {
        self.due_at
    }

    pub fn trouble(&self) -> Option<&str> {
        self.trouble.as_deref()
    }

    pub fn version(&self) -> u32 {
        self.version
    }
}

// every step that is due or underway
pub struct Queue {
    steps: Vec<Step>,
}

impl Queue {
    pub fn new(steps: Vec<Step>) -> Self {
        Self { steps }
    }

    // the step to do next: of the errand with the fewest underway, so a large errand can't starve a small one
    pub fn next(&self, lane: Lane, now: OffsetDateTime) -> Option<&Step> {
        self.waiting(lane)
            .filter(|step| step.due_at <= now)
            .min_by_key(|step| (self.underway(step.errand), step.due_at))
    }

    // when there may be one, if nothing else happens first
    pub fn next_at(&self, lane: Lane) -> Option<OffsetDateTime> {
        self.waiting(lane).map(|step| step.due_at).min()
    }

    // a chat is told one thing at a time, so what it is told keeps its order
    fn waiting(&self, lane: Lane) -> impl Iterator<Item = &Step> {
        let is_open = move |step: &&Step| match lane {
            Lane::Broker | Lane::Models => true,
            Lane::Chat => !self.steps.iter().any(|other| {
                other.state == StepState::Underway
                    && other.work.lane() == lane
                    && other.person == step.person
            }),
        };

        self.steps
            .iter()
            .filter(move |step| step.state == StepState::Due && step.work.lane() == lane)
            .filter(is_open)
    }

    fn underway(&self, errand: ErrandId) -> usize {
        let underway = self.steps.iter().filter(|step| step.state == StepState::Underway);

        underway.filter(|step| step.errand == errand).count()
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;
    use uuid::uuid;

    use super::*;

    #[test]
    fn a_step_is_tried_again_after_longer_waits_then_fails_and_an_answer_waits_for_its_chat() {
        let start = datetime!(2026-01-01 10:00 UTC);
        let errand = ErrandId::new(uuid!("11111111-1111-1111-1111-111111111111"));
        let john = TelegramId::new(100);
        let outage = Trouble::Passing {
            reason: "nobody answers".to_owned(),
            wait: None,
        };
        let flood = Trouble::Passing {
            reason: "too many messages".to_owned(),
            wait: Some(Duration::seconds(20)),
        };
        let refusal = Trouble::Lasting {
            reason: "it makes no sense".to_owned(),
        };

        let sift = Step::new(
            errand,
            john,
            Work::Sift {
                revision: 1,
                round: 0,
            },
            start,
        );
        let answer = Step::new(
            errand,
            john,
            Work::Answer {
                revision: 1,
                round: 0,
            },
            start,
        );
        let tried = |step: &Step, troubles: &[&Trouble]| {
            let troubled = troubles.iter().fold(step.clone(), |step, trouble| {
                step.claimed(start).troubled(trouble, start)
            });
            let wait = troubled.due_at() - start;

            format!("{:?} after {} s", troubled.state(), wait.whole_seconds())
        };

        assert_eq!(
            [
                tried(&sift, &[&outage]),
                tried(&sift, &[&outage, &outage]),
                tried(&sift, &[&outage, &outage, &outage]),
                tried(&sift, &[&outage, &outage, &outage, &outage]),
                tried(&sift, &[&refusal]),
                tried(&answer, &[&flood]),
                tried(&answer, &[&outage, &outage, &outage, &outage]),
                tried(&answer, &[&refusal]),
            ],
            [
                "Due after 1 s",
                "Due after 5 s",
                "Due after 30 s",
                "Failed after 0 s",
                "Failed after 0 s",
                "Due after 20 s",
                "Due after 60 s",
                "Failed after 0 s",
            ]
        );
    }

    #[test]
    fn the_errand_with_the_fewest_steps_underway_goes_first_and_a_chat_hears_one_answer_at_a_time()
    {
        let start = datetime!(2026-01-01 10:00 UTC);
        let large = ErrandId::new(uuid!("11111111-1111-1111-1111-111111111111"));
        let small = ErrandId::new(uuid!("22222222-2222-2222-2222-222222222222"));
        let john = TelegramId::new(100);
        let jane = TelegramId::new(200);
        let order = |slot: u128| OrderId::new(Uuid::from_u128(slot));
        let step = |errand, person, work, seconds| {
            Step::new(errand, person, work, start + Duration::seconds(seconds))
        };

        let queue = Queue::new(vec![
            step(large, john, Work::Ask(order(1)), 0).claimed(start),
            step(large, john, Work::Ask(order(2)), 0),
            step(small, john, Work::Ask(order(3)), 1),
            step(
                large,
                john,
                Work::Answer {
                    revision: 1,
                    round: 0,
                },
                0,
            )
            .claimed(start),
            step(
                small,
                john,
                Work::Answer {
                    revision: 1,
                    round: 0,
                },
                0,
            ),
            step(
                small,
                jane,
                Work::Answer {
                    revision: 2,
                    round: 0,
                },
                2,
            ),
        ]);
        let next = |lane, seconds| {
            queue.next(lane, start + Duration::seconds(seconds)).map(|step| step.work())
        };

        assert_eq!(next(Lane::Broker, 0), Some(Work::Ask(order(2))));
        assert_eq!(next(Lane::Broker, 1), Some(Work::Ask(order(3))));
        assert_eq!(next(Lane::Chat, 1), None);
        assert_eq!(
            next(Lane::Chat, 2),
            Some(Work::Answer {
                revision: 2,
                round: 0
            })
        );
        assert_eq!(
            queue.next_at(Lane::Chat),
            Some(start + Duration::seconds(2))
        );
        assert_eq!(queue.next_at(Lane::Models), None);
    }
}
