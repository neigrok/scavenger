use std::collections::HashSet;

use llm::conversation::{Message, ToolOutcome};
use shopper_domain::task::{Task, TaskState};
use time::{Duration, OffsetDateTime};

// the work a task may do before it reports: so many tool calls, and until the hour its report is due. Planning and
// reporting are always open to it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Budget {
    most_calls: usize,
    calls_left: usize,
    report_by: Option<OffsetDateTime>,
}

impl Budget {
    const FEW_CALLS: usize = 10;
    const LITTLE_TIME: Duration = Duration::minutes(10);

    // what is left once the calls made since the last report are taken off. A watching task owes no report, and starts
    // anew at each turn
    pub fn new(task: &Task, messages: &[Message], most_calls: usize) -> Self {
        let mut done = HashSet::new();
        for message in messages {
            if let Message::Answers(answers) = message {
                let ran = answers
                    .iter()
                    .filter(|answer| matches!(answer.outcome(), ToolOutcome::Done(_)));
                done.extend(ran.map(|answer| answer.call_id()));
            }
        }

        let is_watching = task.state() == TaskState::Watching;
        let mut spent = 0;
        for message in messages {
            match message {
                Message::Model(reply) => {
                    for call in reply.calls() {
                        if Self::is_report(call.name()) && done.contains(call.id()) {
                            spent = 0;
                        } else if Self::is_counted(call.name()) {
                            spent += 1;
                        }
                    }
                }
                Message::TurnSystem(_) if is_watching => spent = 0,
                Message::User(_)
                | Message::System(_)
                | Message::TurnSystem(_)
                | Message::Answers(_) => {}
            }
        }

        Self {
            most_calls,
            calls_left: most_calls.saturating_sub(spent),
            report_by: task.report_by(),
        }
    }

    pub fn is_report(tool: &str) -> bool {
        ["report", "advise"].contains(&tool)
    }

    pub fn is_counted(tool: &str) -> bool {
        !Self::is_report(tool) && tool != "plan"
    }

    // takes one call off, or says why none is left
    pub fn spend(&mut self, now: OffsetDateTime) -> Result<(), String> {
        if self.calls_left == 0 {
            return Err(format!(
                "not run: the {} tool calls before a report are spent. Report what you have now",
                self.most_calls
            ));
        }
        if self.report_by.is_some_and(|report_by| report_by <= now) {
            return Err(
                "not run: the hour to your report is over. Report what you have now".to_owned(),
            );
        }

        self.calls_left -= 1;
        Ok(())
    }

    pub fn is_nearly_over(&self, now: OffsetDateTime) -> bool {
        let is_late = self.report_by.is_some_and(|report_by| report_by - now <= Self::LITTLE_TIME);

        is_late || self.calls_left <= Self::FEW_CALLS
    }

    // told beside an answer once the end is near
    pub fn warning(&self, now: OffsetDateTime) -> Option<String> {
        let time_left = self.report_by.map(|report_by| report_by - now);

        match time_left {
            _ if self.calls_left <= Self::FEW_CALLS => Some(format!(
                "(Tool calls left before you must report: {}.)",
                self.calls_left
            )),
            Some(left) if left <= Self::LITTLE_TIME => Some(format!(
                "(Minutes left before your report is due: {}.)",
                left.whole_minutes().max(0)
            )),
            Some(_) | None => None,
        }
    }

    pub fn reported(&mut self) {
        self.calls_left = self.most_calls;
        self.report_by = None;
    }
}

#[cfg(test)]
mod tests {
    use llm::conversation::{Block, Reply, ToolAnswer, ToolCall};
    use serde_json::value::RawValue;
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::people::TelegramId;
    use shopper_domain::task::TaskId;
    use shopper_domain::watch::WatchCadence;
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;

    fn made(tool: &str, times: usize, is_done: bool) -> Vec<Message> {
        let calls = (0..times)
            .map(|time| {
                let id = format!("{tool}-{time}-{is_done}");
                let input = RawValue::from_string("{}".to_owned()).unwrap();
                ToolCall::new(&id, tool, input)
            })
            .collect::<Vec<_>>();
        let outcome = match is_done {
            true => ToolOutcome::Done("Fine.".to_owned()),
            false => ToolOutcome::Failed("It is blank.".to_owned()),
        };
        let answers = calls.iter().map(|call| ToolAnswer::new(call, outcome.clone())).collect();

        vec![
            Message::TurnSystem("It is noon.".to_owned()),
            Message::Model(Reply::new(calls.into_iter().map(Block::Call).collect())),
            Message::Answers(answers),
        ]
    }

    #[test]
    fn a_budget_counts_the_calls_since_the_last_report_that_was_kept_and_the_time_to_the_next() {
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
        .asked_at(now);
        let watching =
            task.clone().reported(false, 0).unwrap().watched(WatchCadence::Daily, now, 0).unwrap();

        let worked = [
            made("read_offer", 100, true),
            made("advise", 1, true),
            made("plan", 5, true),
            made("read_offer", 30, true),
            made("report", 1, false),
            made("rank_offers", 20, true),
        ]
        .concat();
        let left = [&task, &watching]
            .map(|task| Budget::new(task, &worked, 150))
            .map(|left| left.calls_left);
        assert_eq!(left, [100, 130]);

        let mut nearly_spent = Budget::new(&task, &made("read_offer", 149, true), 150);
        let warned = nearly_spent.warning(now);
        let taken = [nearly_spent.spend(now), nearly_spent.spend(now)];
        assert_eq!(
            warned.as_deref(),
            Some("(Tool calls left before you must report: 1.)")
        );
        assert_eq!(
            taken,
            [
                Ok(()),
                Err("not run: the 150 tool calls before a report are spent. Report what you have now"
                    .to_owned())
            ]
        );

        let mut fresh = Budget::new(&task, &[], 150);
        let late = now + Duration::minutes(55);
        let over = now + Duration::minutes(60);
        assert_eq!(fresh.warning(now), None);
        assert_eq!(
            fresh.warning(late).as_deref(),
            Some("(Minutes left before your report is due: 5.)")
        );
        assert_eq!(
            fresh.spend(over),
            Err("not run: the hour to your report is over. Report what you have now".to_owned())
        );
        fresh.reported();
        assert_eq!(fresh.spend(over), Ok(()));
    }
}
