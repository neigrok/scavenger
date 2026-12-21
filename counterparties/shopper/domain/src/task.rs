use std::fmt;

use uuid::Uuid;

use crate::message::MessageId;
use crate::people::TelegramId;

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
    Stopped,
    Failed,
}

impl TaskState {
    pub fn name(self) -> &'static str {
        match self {
            TaskState::Working => "working",
            TaskState::Waiting => "waiting",
            TaskState::Reported => "reported",
            TaskState::Stopped => "stopped",
            TaskState::Failed => "failed",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "working" => Some(TaskState::Working),
            "waiting" => Some(TaskState::Waiting),
            "reported" => Some(TaskState::Reported),
            "stopped" => Some(TaskState::Stopped),
            "failed" => Some(TaskState::Failed),
            _ => None,
        }
    }

    pub fn is_ended(self) -> bool {
        matches!(
            self,
            TaskState::Reported | TaskState::Stopped | TaskState::Failed
        )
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
    version: u32,
}

impl Task {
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

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn with_plan(self, plan: Plan) -> Self {
        Self {
            plan,
            version: self.version + 1,
            ..self
        }
    }

    pub fn with_state(self, state: TaskState) -> Self {
        Self {
            state,
            version: self.version + 1,
            ..self
        }
    }

    pub fn with_tries(self, tries: u32) -> Self {
        Self {
            tries,
            version: self.version + 1,
            ..self
        }
    }

    pub fn with_tries_and_state(self, tries: u32, state: TaskState) -> Self {
        Self {
            tries,
            state,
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
