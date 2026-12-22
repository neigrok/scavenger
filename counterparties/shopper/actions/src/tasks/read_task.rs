use shopper_domain::listing::Listing;
use shopper_domain::task::{PlanMark, Task, TaskId};

use crate::repositories::StoreError;
use crate::tasks::TaskTables;
use shopper_domain::task_report::TaskReport;
use shopper_domain::task_search::{Sought, TaskSearch};
use shopper_domain::watch::{WatchSchedule, WatchState};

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
            let state = if search.is_open() {
                if search.is_done() { "over" } else { "open" }
            } else {
                "over"
            };
            let what = match search.sought() {
                Sought::Listings { name, .. } => format!("listings for {name}"),
                Sought::Market { segment } => format!("market of {}", segment.json()),
                Sought::Report { about, .. } => format!("report on {about}"),
            };
            out.push_str(&format!("\n- {}: {state}", what));
            for source in search.sources() {
                out.push_str(&format!("; {} {:?}", source.title(), source.state()));
            }
        }
        out.push_str(&format!("\nListings found: {}", self.listings.len()));
        if let Some(cadence) = task.watch_cadence() {
            let until = task
                .watch_until()
                .map(|until| format!(", until {}", until.date()))
                .unwrap_or_default();
            out.push_str(&format!(
                "\nWatch: every {}{until}",
                cadence.name().replace('_', " ")
            ));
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
                if let Some(picks) = report.body().picks() {
                    out.push_str(&format!("\nAdvice: {}", picks.advice()));
                    for pick in picks.picks() {
                        let score = pick
                            .score()
                            .map_or("no score".to_owned(), |s| format!("{}/100", s.value()));
                        let price = pick.price().unwrap_or("price not said");
                        out.push_str(&format!(
                            "\n- #{} \"{}\", {price}, Meets your needs: {score}. {}",
                            pick.listing().value(),
                            pick.name(),
                            pick.speaks_for()
                        ));
                        for judged in pick.judged() {
                            out.push_str(&format!(
                                "; {}: {} {}",
                                judged.need().what(),
                                judged.meets().name(),
                                judged.why()
                            ));
                        }
                    }
                    for warning in picks.warnings() {
                        out.push_str(&format!(
                            "\nWarning: {} ({})",
                            warning.text(),
                            warning.source().url()
                        ));
                    }
                    for passed in picks.passed_over() {
                        let numbers = passed
                            .listings()
                            .iter()
                            .map(|n| format!("#{}", n.value()))
                            .collect::<Vec<_>>()
                            .join(", ");
                        out.push_str(&format!("\nNot picked: {}: {numbers}", passed.why()));
                    }
                }
            }
        }
        out
    }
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
