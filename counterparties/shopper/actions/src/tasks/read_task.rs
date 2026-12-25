use shopper_domain::buying::advice::{Advised, Verdict};
use shopper_domain::buying::purchase::Purchase;
use shopper_domain::buying::value::Value;
use shopper_domain::choosing::pick::{Picked, Role};
use shopper_domain::listing::Listing;
use shopper_domain::task::{PlanMark, Task, TaskId};
use shopper_domain::task_report::TaskReport;
use shopper_domain::task_search::{Sought, TaskSearch};
use shopper_domain::watch::{WatchSchedule, WatchState};

use crate::repositories::StoreError;
use crate::tasks::TaskTables;

#[derive(Clone, Debug)]
pub struct TaskReading {
    pub task: Task,
    pub searches: Vec<TaskSearch>,
    pub reports: Vec<TaskReport>,
    pub listings: Vec<Listing>,
    pub watches: Vec<WatchSchedule>,
    // none for a task that only finds something out
    pub purchase: Option<Purchase>,
}

impl TaskReading {
    pub fn words(&self) -> String {
        let task = &self.task;
        let mut out = format!(
            "Task {} \"{}\" is {}.\nBrief: {}",
            task.id(),
            task.title(),
            task.state().name(),
            task.brief()
        );
        if !task.plan().steps().is_empty() {
            out.push_str("\nPlan:");
            for step in task.plan().steps() {
                let mark = match step.mark() {
                    PlanMark::Todo => "[ ]",
                    PlanMark::Doing => "[~]",
                    PlanMark::Done => "[x]",
                };
                out.push_str(&format!("\n{} {}", mark, step.text()));
            }
        }
        if let Some(criteria) = self.purchase.as_ref().and_then(Purchase::criteria) {
            out.push_str(&format!("\nWhat decides it:\n{}", criteria.words()));
        }
        out.push_str("\nSearches:");
        if self.searches.is_empty() {
            out.push_str("\nnone");
        }
        for search in &self.searches {
            let state = if search.is_done() { "over" } else { "open" };
            let what = match search.sought() {
                Sought::Listings { name, .. } => format!("listings for {name}"),
                Sought::Report { about, .. } => format!("report on {about}"),
            };
            out.push_str(&format!("\n- {}: {state}", what));
            for source in search.sources() {
                out.push_str(&format!("; {} {}", source.title(), source.state().words()));
            }
        }
        out.push_str(&format!("\nListings found: {}", self.listings.len()));
        if let Some(cadence) = task.watch_cadence() {
            let until = task
                .watch_until()
                .map(|until| format!(", until {}", until.date()))
                .unwrap_or_default();
            out.push_str(&format!("\nWatch: {}{until}", cadence.words()));
            for watch in self.watches.iter().filter(|watch| watch.state() != WatchState::Ended) {
                out.push_str(&format!("\n- {}: {}", watch.name(), watch.state().name()));
                if let Some(error) = watch.last_error() {
                    out.push_str(&format!(" ({error})"));
                }
            }
        }
        if !self.reports.is_empty() {
            out.push_str("\nReports:");
            for report in &self.reports {
                if let Some(words) = report.body().words() {
                    out.push_str(&format!("\n{}", words.trim()));
                }
                if let Some(pick) = report.body().pick() {
                    out.push_str(&format!("\nAdvice: {}", pick.words()));
                    if pick.offers().is_empty() {
                        out.push_str("\nNothing is good enough yet");
                    }
                    for offer in pick.offers() {
                        out.push_str(&format!("\n{}", picked_words(offer)));
                    }
                    out.push_str(&format!("\nChosen from {} offers.", pick.seen()));
                    if !pick.unfinished().is_empty() {
                        let unfinished = pick.unfinished().join(", ");
                        out.push_str(&format!(
                            "\nThese hadn't finished looking then: {unfinished}."
                        ));
                    }
                }
                let Some(advice) = report.body().advice() else {
                    continue;
                };
                out.push_str(&format!("\nAdvice: {}", advice.words()));
                match advice.verdict() {
                    Verdict::Take { lead, runner_up } => {
                        out.push_str(&format!("\nTake {}", advised_words(lead)));
                        if let Some(runner_up) = runner_up {
                            out.push_str(&format!("\nNext to it {}", advised_words(runner_up)));
                        }
                    }
                    Verdict::NothingYet { nearest } => {
                        out.push_str("\nNothing is good enough yet");
                        if let Some(nearest) = nearest {
                            out.push_str(&format!("; the nearest is {}", advised_words(nearest)));
                        }
                    }
                }

                if let Some(ask) = advice.ask_first() {
                    out.push_str(&format!(
                        "\nTo ask about first, as it would lead with {}: {}",
                        ask.at_best().value(),
                        advised_words(ask)
                    ));
                }
                for support in advice.rests_on() {
                    out.push_str(&format!(
                        "\nThe lead hangs on one fact: {} is {}, against {} of {}.",
                        support.variable(),
                        support.known().value(),
                        support.of_other().value(),
                        support.other_kind()
                    ));
                }

                let kept_out = advice.kept_out().iter();
                let kept_out = kept_out.map(|(reason, count)| format!("{reason} ({count})"));
                out.push_str(&format!(
                    "\nChosen from {} offers; good enough is {} of 100. Kept out by: {}.",
                    advice.seen(),
                    advice.bar().value(),
                    match kept_out.collect::<Vec<_>>().join("; ") {
                        none if none.is_empty() => "nothing".to_owned(),
                        reasons => reasons,
                    }
                ));
                let judged_by = advice.judged_by().iter();
                let judged_by =
                    judged_by.map(|(concern, share)| format!("{} {share}%", concern.name()));
                out.push_str(&format!(
                    "\nWhat counted: {}.",
                    judged_by.collect::<Vec<_>>().join(", ")
                ));
                if !advice.left_open().is_empty() {
                    let left_open = advice.left_open().join("; ");
                    out.push_str(&format!("\nNot taken into account: {left_open}."));
                }
                if !advice.unfinished().is_empty() {
                    let unfinished = advice.unfinished().join(", ");
                    out.push_str(&format!(
                        "\nThese hadn't finished looking then: {unfinished}."
                    ));
                }
            }
        }
        out
    }
}

fn picked_words(offer: &Picked) -> String {
    let role = match offer.role() {
        Role::Take => "Take",
        Role::Nearest => "Nothing is good enough yet; the nearest is",
        Role::Next => "Next to it",
        Role::AskFirst => {
            "To ask about first, as it would be the better buy if its seller answers well:"
        }
    };
    let said = |name: &str, money: Option<String>| money.map(|money| format!("{name} {money}"));
    let figures = [
        said("asks", offer.price().map(ToString::to_string)),
        said(
            "such offers ask",
            offer.usual_price().map(|price| price.to_string()),
        ),
        said(
            "costs in a year",
            offer.cost_a_year().map(|cost| cost.to_string()),
        ),
    ];
    let told = |heading: &str, lines: &[String]| match lines {
        [] => String::new(),
        lines => format!(" {heading}: {}.", lines.join("; ")),
    };

    format!(
        "{role} #{} \"{}\": {}.{}{}{}",
        offer.listing().value(),
        offer.name(),
        figures.into_iter().flatten().collect::<Vec<_>>().join(", "),
        told("For it", offer.speaks_for()),
        told("Against it", offer.speaks_against()),
        told("To ask its seller", offer.to_ask())
    )
}

fn advised_words(offer: &Advised) -> String {
    let said = |name: &str, money: Option<String>| money.map(|money| format!("{name} {money}"));
    let figures = [
        said("asks", offer.price().map(ToString::to_string)),
        said(
            "such offers ask",
            offer.fair_price().map(ToString::to_string),
        ),
        said(
            "loses in a year",
            offer.loss_a_year().map(ToString::to_string),
        ),
        said(
            "costs in a year",
            offer.cost_a_year().map(ToString::to_string),
        ),
    ];
    let figures = figures.into_iter().flatten().collect::<Vec<_>>().join(", ");

    let place = offer.place();
    let parts = place.parts().iter().map(|part| {
        let value = part.known().map(|known| known.value());
        let value = value.map_or("nobody says".to_owned(), Value::to_string);

        format!("{} {value}", part.variable())
    });
    let unsaid = place.unsaid().iter().map(ToString::to_string);
    let to_find_out = unsaid.chain(place.doubts().iter().cloned()).collect::<Vec<_>>();
    let to_find_out = match to_find_out.as_slice() {
        [] => String::new(),
        open => format!(" Still to find out: {}.", open.join("; ")),
    };
    let only_if = offer.only_if().iter().map(ToString::to_string).collect::<Vec<_>>();
    let only_if = match only_if.as_slice() {
        [] => String::new(),
        only_if => format!(
            " Only if its seller can show a good answer on: {}.",
            only_if.join(", ")
        ),
    };
    let told = |heading: &str, lines: &[String]| match lines {
        [] => String::new(),
        lines => format!(" {heading}: {}.", lines.join("; ")),
    };

    format!(
        "#{} \"{}\", {}/100: {figures}.{only_if}{}{}{} It has: {}.{to_find_out}",
        offer.listing().value(),
        offer.name(),
        offer.score().value(),
        told("For it", offer.speaks_for()),
        told("Against it", offer.speaks_against()),
        told("To ask its seller", offer.to_ask()),
        parts.collect::<Vec<_>>().join(", ")
    )
}

pub struct ReadTask<'a> {
    tables: TaskTables<'a>,
}

impl<'a> ReadTask<'a> {
    pub fn new(tables: TaskTables<'a>) -> Self {
        Self { tables }
    }

    pub async fn run(&self, id: TaskId) -> Result<Option<TaskReading>, StoreError> {
        let Some(task) = self.tables.tasks.find(id).await? else {
            return Ok(None);
        };
        let searches = self.tables.searches.by_task(id).await?;
        let reports = self.tables.reports.by_task(id).await?;
        let listings = self.tables.listings.by_task(id).await?;
        let watches = self.tables.schedules.by_task(id).await?;
        let purchase = self.tables.bought.purchases.find(id).await?;
        Ok(Some(TaskReading {
            task,
            searches,
            reports,
            listings,
            watches,
            purchase,
        }))
    }
}
