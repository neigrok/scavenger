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
        Ok(Some(TaskReading {
            task,
            searches,
            reports,
            listings,
            watches,
        }))
    }
}
