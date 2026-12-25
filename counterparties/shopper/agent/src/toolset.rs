use async_trait::async_trait;
use llm::conversation::{ServerTool, Tool, ToolCall, ToolOutcome, Toolbox};
use shopper_domain::task::TaskId;
use time::OffsetDateTime;
use tokio::sync::Mutex;
use tokio::time::Instant;

use crate::budget::Budget;

// what makes one task agent another: the page it works by, the tools it has and how much it may do before it reports
#[async_trait]
pub trait Toolset: Send + Sync {
    fn instructions(&self) -> &'static str;
    fn most_calls(&self) -> usize;
    fn tools(&self) -> &[Tool];
    fn server_tools(&self) -> &[ServerTool];
    fn skill_index(&self) -> String;

    // near the end of its budget what is still open is told with an advice rather than settled
    async fn run(
        &self,
        task: TaskId,
        call: &ToolCall,
        is_due: bool,
        now: OffsetDateTime,
    ) -> ToolOutcome;
}

// a toolset for one turn of one task, within what is left of its budget
pub struct TurnTools<'a> {
    toolset: &'a dyn Toolset,
    task: TaskId,
    now: OffsetDateTime,
    began: Instant,
    budget: Mutex<Budget>,
}

impl<'a> TurnTools<'a> {
    pub fn new(
        toolset: &'a dyn Toolset,
        task: TaskId,
        budget: Budget,
        now: OffsetDateTime,
    ) -> Self {
        Self {
            toolset,
            task,
            now,
            began: Instant::now(),
            budget: Mutex::new(budget),
        }
    }
}

#[async_trait]
impl Toolbox for TurnTools<'_> {
    fn tools(&self) -> &[Tool] {
        self.toolset.tools()
    }

    fn server_tools(&self) -> &[ServerTool] {
        self.toolset.server_tools()
    }

    async fn answer(&self, call: &ToolCall) -> ToolOutcome {
        let now = self.now + self.began.elapsed();
        let mut budget = self.budget.lock().await;
        if Budget::is_counted(call.name())
            && let Err(spent) = budget.spend(now)
        {
            return ToolOutcome::Failed(spent);
        }

        let is_due = budget.is_nearly_over(now);
        match self.toolset.run(self.task, call, is_due, now).await {
            ToolOutcome::Done(answer) if Budget::is_report(call.name()) => {
                budget.reported();
                ToolOutcome::Done(answer)
            }
            ToolOutcome::Done(answer) => match budget.warning(self.now + self.began.elapsed()) {
                Some(warning) => ToolOutcome::Done(format!("{answer}\n\n{warning}")),
                None => ToolOutcome::Done(answer),
            },
            failed @ ToolOutcome::Failed(_) => failed,
        }
    }
}
