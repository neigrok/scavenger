use shopper_actions::chat::{Progress, TaskLive};
use shopper_domain::listing::Listing;
use shopper_domain::task::Task;
use time::macros::offset;

use crate::phrases::Phrases;

pub const LOCAL_TIME: time::UtcOffset = offset!(+4);

// how a task goes, in the one line its person sees while it does
pub fn progress_words(live: &TaskLive) -> String {
    let phrases = Phrases::beside(live.title());

    match live.progress() {
        Progress::Doing(Some(step)) => format!("{step}…"),
        Progress::Doing(None) => phrases.starting.to_owned(),
        Progress::Watching { cadence, until } => {
            let cadence = cadence.map(|cadence| phrases.cadence(cadence).to_owned());
            let until = until.map(|until| {
                let date = until.to_offset(LOCAL_TIME).date();
                format!(
                    "{} {:02}.{:02}",
                    phrases.until,
                    date.day(),
                    u8::from(date.month())
                )
            });
            let how = [Some(phrases.watching.to_owned()), cadence, until];

            how.into_iter().flatten().collect::<Vec<_>>().join(", ")
        }
        Progress::Reported => phrases.reported.to_owned(),
        Progress::Stopped => phrases.stopped.to_owned(),
        Progress::Failed => phrases.failed.to_owned(),
    }
}

pub fn listing_words(task: &Task, listing: &Listing) -> String {
    let phrases = Phrases::beside(task.title());
    let price = listing.offer().price().map(|price| phrases.money(price));
    let named = [Some(listing.title().to_owned()), price];
    let named = named.into_iter().flatten().collect::<Vec<_>>().join(", ");

    match listing.url() {
        Some(url) => format!("{named}\n{url}"),
        None => named,
    }
}

#[cfg(test)]
mod tests {
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::people::TelegramId;
    use shopper_domain::task::{Plan, PlanMark, PlanStep, TaskId};
    use shopper_domain::watch::WatchCadence;
    use time::macros::datetime;

    use super::*;

    #[test]
    fn a_task_tells_the_step_it_is_on_and_how_it_ended_in_a_plain_line() {
        let john = TelegramId::new(100);
        let asked = MessageId::new(TelegramId::new(1), john, MessageNumber::new(1));
        let id = TaskId::new(uuid::Uuid::nil());
        let started = Task::new(id, john, "Grey sofa", "A grey sofa", asked);
        let planned = started.clone().with_plan(Plan::new(vec![
            PlanStep::new("Learn the prices", PlanMark::Done),
            PlanStep::new("Look for sofas", PlanMark::Doing),
        ]));
        let reported = planned.clone().reported(false, 0).unwrap();
        let until = datetime!(2026-01-31 10:00 UTC);
        let watching = reported.clone().watched(WatchCadence::Daily, until, 0).unwrap();

        let told = [started, planned, reported, watching];

        assert_eq!(
            told.map(|task| progress_words(&TaskLive::new(&task))),
            [
                "Getting started…",
                "Look for sofas…",
                "Done.",
                "I'm watching for a better one, every day, until 31.01",
            ]
        );
    }
}
