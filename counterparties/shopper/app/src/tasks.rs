use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use counterparty::placing::port::Broker;
use shopper_actions::chat::{Chat, ChatError};
use shopper_actions::choosing::offer_queries::OfferQueries;
use shopper_actions::live::paint_tasks::{PaintError, PaintTasks};
use shopper_actions::log::follow_tasks::{FollowTasks, FollowTasksError};
use shopper_actions::repositories::{
    Batches, CursorRepository, PersonRepository, SessionRepository, TaskLiveMessageRepository,
};
use shopper_actions::searches::cancel_orders::CancelOrders;
use shopper_actions::searches::close_searches::CloseSearches;
use shopper_actions::tasks::TaskTables;
use shopper_actions::tasks::due::DueTasks;
use shopper_actions::tasks::end_watches::EndWatches;
use shopper_actions::tasks::take_turn::{TakeTaskTurn, TaskTurnOutcome};
use shopper_actions::tasks::task_agent::TaskAgent;
use shopper_actions::tasks::tell_market::TellMarket;
use shopper_actions::tasks::wake_watches::WakeWatches;
use shopper_actions::watches::settle::SettleWatches;
use shopper_domain::task::TaskId;
use tracing::{Instrument, info, info_span, warn};

use crate::error::Error;
use crate::timing::Bell;

pub struct TaskScheduler<'a> {
    pub broker: &'a dyn Broker,
    pub cursor: &'a dyn CursorRepository,
    pub tables: TaskTables<'a>,
    pub sessions: &'a dyn SessionRepository,
    pub entries: &'a dyn shopper_actions::repositories::EntryRepository,
    pub notices: &'a dyn shopper_actions::repositories::NoticeRepository,
    pub facts: &'a dyn shopper_actions::repositories::FactRepository,
    pub people: &'a dyn PersonRepository,
    pub live_messages: &'a dyn TaskLiveMessageRepository,
    pub batches: &'a dyn Batches,
    pub chat: &'a dyn Chat,
    pub queries: &'a dyn OfferQueries,
    pub agent: &'a dyn TaskAgent,
}

impl<'a> TaskScheduler<'a> {
    const RETRYING: Duration = Duration::from_secs(30);
    // as often as a chat takes changes to its messages without shutting the bot out
    const PAINTING: Duration = Duration::from_secs(3);

    pub async fn follow(&self, bell: &Bell<'_>) -> Result<(), Error> {
        let follow = FollowTasks::new(
            self.broker,
            self.cursor,
            self.tables,
            self.people,
            self.batches,
        );
        while !bell.is_stopping() {
            match follow.run(bell.now()).await {
                Ok(_) => {}
                Err(FollowTasksError::Broker(error)) => {
                    warn!(%error, "the broker's log can't be read yet");
                    bell.pause(Duration::from_secs(5)).await;
                }
                Err(error @ (FollowTasksError::Commit(_) | FollowTasksError::Store(_))) => {
                    warn!(%error, "what the broker's log tells can't be kept yet");
                    bell.pause(Duration::from_secs(5)).await;
                }
            }
        }
        Ok(())
    }

    pub async fn close(&self, bell: &Bell<'_>) -> Result<(), Error> {
        let close = CloseSearches::new(self.tables, self.people, self.batches);
        let wake = WakeWatches::new(self.tables, self.queries, self.people, self.batches);
        let end = EndWatches::new(self.tables, self.batches);
        let tell = TellMarket::new(self.tables, self.batches);
        while !bell.is_stopping() {
            if let Err(error) = close.run(bell.now()).await {
                warn!(%error, "the searches can't be closed yet");
            }
            if let Err(error) = wake.run(bell.now()).await {
                warn!(%error, "a watch can't be woken yet");
            }
            if let Err(error) = end.run(bell.now()).await {
                warn!(%error, "a watch can't be ended yet");
            }
            if let Err(error) = tell.run(bell.now()).await {
                warn!(%error, "the market can't be told yet");
            }
            bell.pause(Duration::from_secs(1)).await;
        }
        Ok(())
    }

    pub async fn watches(&self, bell: &Bell<'_>) -> Result<(), Error> {
        let settle = SettleWatches::new(
            self.broker,
            self.tables.tasks,
            self.tables.schedules,
            self.tables.searches,
            self.batches,
        );
        let mut turns = 0_u32;
        while !bell.is_stopping() {
            if let Err(error) = settle.run(bell.now()).await {
                warn!(%error, "the watch schedules can't be settled yet");
            }
            if turns.is_multiple_of(30)
                && let Err(error) = settle.reconcile(bell.now()).await
            {
                warn!(%error, "the running watches can't be checked yet");
            }
            turns = turns.wrapping_add(1);
            bell.pause(Duration::from_secs(2)).await;
        }
        Ok(())
    }

    pub async fn cancel(&self, bell: &Bell<'_>) -> Result<(), Error> {
        let cancel = CancelOrders::new(
            self.tables.searches,
            self.tables.tasks,
            self.batches,
            self.broker,
        );
        while !bell.is_stopping() {
            if let Err(error) = cancel.run(bell.now()).await {
                warn!(%error, "a stopped task's orders can't be canceled yet");
            }
            bell.pause(Duration::from_secs(3)).await;
        }
        Ok(())
    }

    pub async fn work(
        &self,
        bell: &Bell<'_>,
        running: Arc<Mutex<HashSet<TaskId>>>,
    ) -> Result<(), Error> {
        let due = DueTasks::new(self.tables.tasks);
        let take = TakeTaskTurn::new(
            shopper_actions::sessions::SessionTables::new(
                self.sessions,
                self.entries,
                self.notices,
                self.facts,
            ),
            self.tables,
            self.people,
            self.batches,
            self.agent,
        );
        while !bell.is_stopping() {
            let candidates = match due.run().await {
                Ok(candidates) => candidates,
                Err(error) => {
                    warn!(%error, "the due tasks can't be read yet");
                    bell.pause(Self::RETRYING).await;
                    continue;
                }
            };
            let picked = {
                let mut running = running.lock().unwrap_or_else(PoisonError::into_inner);
                candidates.into_iter().find(|id| running.insert(*id))
            };
            let Some(id) = picked else {
                bell.pause(Duration::from_millis(250)).await;
                continue;
            };

            // its id is on every line its turn logs, so what a task cost can be read from the log
            let turn = info_span!("task", id = %id);
            let outcome = take.run(id, bell.now()).instrument(turn).await;
            let is_failing = match outcome {
                Ok(TaskTurnOutcome::Unkept(reason)) => {
                    warn!(task = %id, %reason, "a task's turn stopped at a step it couldn't keep");
                    true
                }
                Ok(TaskTurnOutcome::Retrying) => {
                    warn!(task = %id, "a task's turn failed, and is tried again");
                    true
                }
                Ok(
                    outcome @ (TaskTurnOutcome::Idle
                    | TaskTurnOutcome::Continuing
                    | TaskTurnOutcome::Waiting
                    | TaskTurnOutcome::Reported
                    | TaskTurnOutcome::Watched
                    | TaskTurnOutcome::Stopped
                    | TaskTurnOutcome::Failed),
                ) => {
                    info!(task = %id, ?outcome, "a task took its turn");
                    false
                }
                Err(error) => {
                    warn!(task = %id, %error, "a task's turn can't be taken yet");
                    true
                }
            };

            // a failing task rests before anyone takes it again, so an outage doesn't spend its tries at once
            if is_failing {
                bell.pause(Self::RETRYING).await;
            }
            running.lock().unwrap_or_else(PoisonError::into_inner).remove(&id);
        }
        Ok(())
    }

    pub async fn paint(&self, bell: &Bell<'_>) -> Result<(), Error> {
        let paint = PaintTasks::new(self.tables.tasks, self.live_messages, self.chat);
        while !bell.is_stopping() {
            match paint.run().await {
                Ok(_) => {}
                Err(PaintError::Store(error)) => {
                    warn!(%error, "the tasks' live messages can't be read yet");
                }
                Err(PaintError::Chat(ChatError::Flooded { wait, .. })) => {
                    warn!(
                        seconds = wait.as_secs(),
                        "Telegram has the live messages wait"
                    );
                    bell.pause(wait).await;
                }
                Err(PaintError::Chat(error)) => {
                    warn!(%error, "a task's live message can't be drawn yet");
                }
            }
            bell.pause(Self::PAINTING).await;
        }
        Ok(())
    }
}
