use std::fmt;

use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::message::MessageId;
use crate::people::TelegramId;
use crate::watch::WatchCadence;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TaskId(Uuid);

impl TaskId {
    pub fn new(id: Uuid) -> Self {
        Self(id)
    }

    pub fn uuid(self) -> Uuid {
        self.0
    }
}

impl fmt::Display for TaskId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskState {
    Working,
    Waiting,
    Reported,
    Watching,
    Stopped,
    Failed,
}

impl TaskState {
    pub fn name(self) -> &'static str {
        match self {
            TaskState::Working => "working",
            TaskState::Waiting => "waiting",
            TaskState::Reported => "reported",
            TaskState::Watching => "watching",
            TaskState::Stopped => "stopped",
            TaskState::Failed => "failed",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "working" => Some(TaskState::Working),
            "waiting" => Some(TaskState::Waiting),
            "reported" => Some(TaskState::Reported),
            "watching" => Some(TaskState::Watching),
            "stopped" => Some(TaskState::Stopped),
            "failed" => Some(TaskState::Failed),
            _ => None,
        }
    }

    // no longer worked: reported and left at that, or over for good
    pub fn is_ended(self) -> bool {
        match self {
            TaskState::Reported | TaskState::Stopped | TaskState::Failed => true,
            TaskState::Working | TaskState::Waiting | TaskState::Watching => false,
        }
    }

    // over for good: nothing it is told brings it back
    pub fn is_over(self) -> bool {
        match self {
            TaskState::Stopped | TaskState::Failed => true,
            TaskState::Working | TaskState::Waiting | TaskState::Reported | TaskState::Watching => {
                false
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("task {task} is {}, and goes on no more", .state.name())]
pub struct TaskOver {
    task: TaskId,
    state: TaskState,
}

impl TaskOver {
    pub fn new(task: TaskId, state: TaskState) -> Self {
        Self { task, state }
    }

    pub fn state(self) -> TaskState {
        self.state
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanMark {
    Todo,
    Doing,
    Done,
}

impl PlanMark {
    pub fn name(self) -> &'static str {
        match self {
            PlanMark::Todo => "todo",
            PlanMark::Doing => "doing",
            PlanMark::Done => "done",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "todo" => Some(PlanMark::Todo),
            "doing" => Some(PlanMark::Doing),
            "done" => Some(PlanMark::Done),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanStep {
    text: String,
    mark: PlanMark,
}

impl PlanStep {
    pub fn new(text: &str, mark: PlanMark) -> Self {
        Self {
            text: text.trim().to_owned(),
            mark,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn mark(&self) -> PlanMark {
        self.mark
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    steps: Vec<PlanStep>,
}

impl Plan {
    pub fn new(steps: Vec<PlanStep>) -> Self {
        Self { steps }
    }

    pub fn steps(&self) -> &[PlanStep] {
        &self.steps
    }
}

// one thing to find out or to buy, worked in the background by an agent of its own until it reports
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    id: TaskId,
    person: TelegramId,
    title: String,
    brief: String,
    state: TaskState,
    plan: Plan,
    asked: MessageId,
    tries: u32,
    report_by: Option<OffsetDateTime>,
    watch_until: Option<OffsetDateTime>,
    watch_cadence: Option<WatchCadence>,
    watch_wakes_at: Option<OffsetDateTime>,
    watch_from: u32,
    market_told_at: Option<OffsetDateTime>,
    version: u32,
}

impl Task {
    // turns that may fail one after another before the task is given up
    const MOST_TRIES: u32 = 3;
    const REPORTS_WITHIN: Duration = Duration::HOUR;

    pub fn new(id: TaskId, person: TelegramId, title: &str, brief: &str, asked: MessageId) -> Self {
        Self {
            id,
            person,
            title: title.trim().to_owned(),
            brief: brief.trim().to_owned(),
            state: TaskState::Working,
            plan: Plan::default(),
            asked,
            tries: 0,
            report_by: None,
            watch_until: None,
            watch_cadence: None,
            watch_wakes_at: None,
            watch_from: 0,
            market_told_at: None,
            version: 1,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn restored(
        id: TaskId,
        person: TelegramId,
        title: &str,
        brief: &str,
        state: TaskState,
        plan: Plan,
        asked: MessageId,
        tries: u32,
        report_by: Option<OffsetDateTime>,
        watch_until: Option<OffsetDateTime>,
        watch_cadence: Option<WatchCadence>,
        watch_wakes_at: Option<OffsetDateTime>,
        watch_from: u32,
        market_told_at: Option<OffsetDateTime>,
        version: u32,
    ) -> Self {
        Self {
            id,
            person,
            title: title.to_owned(),
            brief: brief.to_owned(),
            state,
            plan,
            asked,
            tries,
            report_by,
            watch_until,
            watch_cadence,
            watch_wakes_at,
            watch_from,
            market_told_at,
            version,
        }
    }

    pub fn id(&self) -> TaskId {
        self.id
    }

    pub fn person(&self) -> TelegramId {
        self.person
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn brief(&self) -> &str {
        &self.brief
    }

    pub fn state(&self) -> TaskState {
        self.state
    }

    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    pub fn asked(&self) -> MessageId {
        self.asked
    }

    pub fn tries(&self) -> u32 {
        self.tries
    }

    // when its next report is due; none while nobody waits for one
    pub fn report_by(&self) -> Option<OffsetDateTime> {
        self.report_by
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn watch_until(&self) -> Option<OffsetDateTime> {
        self.watch_until
    }

    pub fn watch_cadence(&self) -> Option<WatchCadence> {
        self.watch_cadence
    }

    pub fn watch_wakes_at(&self) -> Option<OffsetDateTime> {
        self.watch_wakes_at
    }

    pub fn watch_from(&self) -> u32 {
        self.watch_from
    }

    // since when the market is counted that its person is told next; none until its watch is first counted
    pub fn market_told_at(&self) -> Option<OffsetDateTime> {
        self.market_told_at
    }

    // how it is listed to an agent
    pub fn line(&self) -> String {
        format!("- {} \"{}\": {}", self.id, self.title, self.state.name())
    }

    // whether its searches are to be looked for again and again
    pub fn wants_watch(&self) -> bool {
        self.watch_cadence.is_some() && !self.state.is_ended()
    }

    pub fn with_plan(self, plan: Plan) -> Self {
        Self {
            plan,
            version: self.version + 1,
            ..self
        }
    }

    // someone waits for what it finds from now on
    pub fn asked_at(self, now: OffsetDateTime) -> Self {
        Self {
            report_by: Some(now + Self::REPORTS_WITHIN),
            ..self
        }
    }

    // its person told it more, and waits for what it finds
    pub fn told(self, now: OffsetDateTime) -> Result<Self, TaskOver> {
        let version = self.version + 1;
        let woken = self.woken()?;

        Ok(Self { version, ..woken }.asked_at(now))
    }

    // something came for it to read. A watching task reads it and watches on
    pub fn woken(self) -> Result<Self, TaskOver> {
        match self.state {
            TaskState::Stopped | TaskState::Failed => Err(TaskOver::new(self.id, self.state)),
            TaskState::Working | TaskState::Watching => Ok(self),
            TaskState::Waiting | TaskState::Reported => Ok(Self {
                state: TaskState::Working,
                version: self.version + 1,
                ..self
            }),
        }
    }

    // its turn ended with searches still open
    pub fn waiting(self) -> Self {
        Self {
            state: TaskState::Waiting,
            tries: 0,
            version: self.version + 1,
            ..self
        }
    }

    // its turn ended, and another is to come
    pub fn turned(self) -> Self {
        Self {
            tries: 0,
            version: self.version + 1,
            ..self
        }
    }

    // its turn failed; one failure too many in a row, and it is given up
    pub fn tried(self) -> Self {
        let tries = self.tries + 1;
        let state = if tries >= Self::MOST_TRIES {
            TaskState::Failed
        } else {
            self.state
        };

        Self {
            tries,
            state,
            version: self.version + 1,
            ..self
        }
    }

    // a report is out: a task whose searches are scheduled watches on from the listings it has seen, any other is done
    pub fn reported(self, is_scheduled: bool, seen: u32) -> Result<Self, TaskOver> {
        let reported = Self {
            tries: 0,
            report_by: None,
            version: self.version + 1,
            ..self
        };

        match reported.state {
            TaskState::Stopped | TaskState::Failed => {
                Err(TaskOver::new(reported.id, reported.state))
            }
            TaskState::Watching => Ok(reported),
            TaskState::Working | TaskState::Waiting | TaskState::Reported
                if is_scheduled && reported.watch_cadence.is_some() =>
            {
                Ok(Self {
                    state: TaskState::Watching,
                    watch_wakes_at: None,
                    watch_from: seen,
                    ..reported
                })
            }
            TaskState::Working | TaskState::Waiting | TaskState::Reported => Ok(Self {
                state: TaskState::Reported,
                watch_until: None,
                watch_cadence: None,
                watch_wakes_at: None,
                watch_from: 0,
                market_told_at: None,
                ..reported
            }),
        }
    }

    pub fn stopped(self) -> Self {
        Self {
            state: TaskState::Stopped,
            version: self.version + 1,
            ..self
        }
    }

    // a task that reported watches from the listings it has seen; one at work watches once it reports
    pub fn watched(
        self,
        cadence: WatchCadence,
        until: OffsetDateTime,
        seen: u32,
    ) -> Result<Self, TaskOver> {
        let watched = Self {
            watch_until: Some(until),
            watch_cadence: Some(cadence),
            version: self.version + 1,
            ..self
        };

        match watched.state {
            TaskState::Stopped | TaskState::Failed => Err(TaskOver::new(watched.id, watched.state)),
            TaskState::Working | TaskState::Waiting | TaskState::Watching => Ok(watched),
            TaskState::Reported => Ok(Self {
                state: TaskState::Watching,
                watch_wakes_at: None,
                watch_from: seen,
                ..watched
            }),
        }
    }

    pub fn unwatched(self) -> Self {
        let state = match self.state {
            TaskState::Watching => TaskState::Reported,
            TaskState::Working
            | TaskState::Waiting
            | TaskState::Reported
            | TaskState::Stopped
            | TaskState::Failed => self.state,
        };

        Self {
            state,
            watch_until: None,
            watch_cadence: None,
            watch_wakes_at: None,
            watch_from: 0,
            market_told_at: None,
            version: self.version + 1,
            ..self
        }
    }

    // a look brought something new, to be read at this time with what else comes until then
    pub fn waking_at(self, at: OffsetDateTime) -> Self {
        Self {
            watch_wakes_at: Some(at),
            version: self.version + 1,
            ..self
        }
    }

    // its person is told of the market up to now, and it is counted anew from here
    pub fn market_told(self, now: OffsetDateTime) -> Self {
        Self {
            market_told_at: Some(now),
            version: self.version + 1,
            ..self
        }
    }

    // it was woken to read what its looks brought, up to this listing
    pub fn looked(self, seen: u32) -> Self {
        Self {
            watch_wakes_at: None,
            watch_from: seen,
            version: self.version + 1,
            ..self
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskLiveMessage {
    task: TaskId,
    message: MessageId,
}

impl TaskLiveMessage {
    pub fn new(task: TaskId, message: MessageId) -> Self {
        Self { task, message }
    }

    pub fn task(self) -> TaskId {
        self.task
    }

    pub fn message(self) -> MessageId {
        self.message
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;
    use crate::message::MessageNumber;

    #[test]
    fn a_task_goes_on_from_each_state_until_it_is_stopped_or_fails_three_turns_in_a_row() {
        let john = TelegramId::new(100);
        let asked = MessageId::new(TelegramId::new(1), john, MessageNumber::new(4));
        let now = datetime!(2026-01-01 10:00 UTC);
        let task = Task::new(
            TaskId::new(Uuid::from_u128(1)),
            john,
            "A car",
            "Cheap",
            asked,
        );

        let waiting = task.clone().waiting();
        let woken = waiting.clone().woken().unwrap();
        let reported = woken.clone().reported(false, 7).unwrap();
        let told = reported.clone().woken().unwrap();
        let watching = reported.clone().watched(WatchCadence::Daily, now, 7).unwrap();
        let read = watching.clone().woken().unwrap();
        let failing = task.clone().tried().tried();
        let recovered = failing.clone().waiting().tried();
        let failed = failing.clone().tried();
        let stopped = task.clone().stopped();

        let states = [
            &waiting, &woken, &reported, &told, &watching, &read, &failing, &recovered, &failed,
            &stopped,
        ]
        .map(|task| (task.state(), task.tries()));
        assert_eq!(
            states,
            [
                (TaskState::Waiting, 0),
                (TaskState::Working, 0),
                (TaskState::Reported, 0),
                (TaskState::Working, 0),
                (TaskState::Watching, 0),
                (TaskState::Watching, 0),
                (TaskState::Working, 2),
                (TaskState::Waiting, 1),
                (TaskState::Failed, 3),
                (TaskState::Stopped, 0),
            ]
        );
        assert_eq!(watching.watch_from(), 7);

        let over = TaskOver::new(task.id(), TaskState::Stopped);
        assert_eq!(stopped.clone().woken(), Err(over));
        assert_eq!(stopped.clone().reported(false, 0), Err(over));
        assert_eq!(stopped.watched(WatchCadence::Daily, now, 0), Err(over));
        assert_eq!(
            failed.woken().unwrap_err().to_string(),
            "task 00000000-0000-0000-0000-000000000001 is failed, and goes on no more"
        );
    }

    #[test]
    fn a_task_asked_to_watch_while_at_work_watches_once_it_reports_with_its_searches_scheduled() {
        let john = TelegramId::new(100);
        let asked = MessageId::new(TelegramId::new(1), john, MessageNumber::new(4));
        let now = datetime!(2026-01-01 10:00 UTC);
        let task = Task::new(
            TaskId::new(Uuid::from_u128(1)),
            john,
            "A car",
            "Cheap",
            asked,
        )
        .asked_at(now)
        .watched(WatchCadence::Hourly, now, 0)
        .unwrap();

        let watching = task.clone().reported(true, 3).unwrap();
        let done = task.clone().reported(false, 3).unwrap();
        let again = watching.clone().reported(true, 9).unwrap();

        let watches = [&task, &watching, &done, &again].map(|task| {
            (
                task.state(),
                task.watch_cadence().is_some(),
                task.watch_from(),
                task.report_by(),
            )
        });
        assert_eq!(
            watches,
            [
                (
                    TaskState::Working,
                    true,
                    0,
                    Some(datetime!(2026-01-01 11:00 UTC))
                ),
                (TaskState::Watching, true, 3, None),
                (TaskState::Reported, false, 0, None),
                (TaskState::Watching, true, 3, None),
            ]
        );
    }
}
