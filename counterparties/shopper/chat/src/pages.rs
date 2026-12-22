use shopper_actions::chat::{Button, Photo, TaskLive};
use shopper_domain::listing::{Listing, ListingNumber, Mark};
use shopper_domain::needs::Meets;
use shopper_domain::report::Claim;
use shopper_domain::search::SourceState;
use shopper_domain::task::{PlanMark, TaskState};
use shopper_domain::task_picks::ListingPick;
use shopper_domain::task_search::{Sought, TaskSearch};
use telegram_bot::messages::Button as BotButton;
use telegram_bot::pages::{Block, Checklist, Page, Span, Task};
use time::macros::offset;

pub const LOCAL_TIME: time::UtcOffset = offset!(+4);
const STOP: &str = "stop";
const WATCH: &str = "watch";
const UNWATCH: &str = "unwatch";
const LIKED: &str = "liked";
const DISLIKED: &str = "disliked";

pub fn button_data(button: Button) -> String {
    match button {
        Button::Stop => STOP.to_owned(),
        Button::Watch => WATCH.to_owned(),
        Button::Unwatch => UNWATCH.to_owned(),
        Button::Mark { listing, mark } => {
            let mark = match mark {
                Mark::Liked => LIKED,
                Mark::Disliked => DISLIKED,
            };
            format!("{mark}/{}", listing.value())
        }
    }
}

pub fn pressed_button(data: &str) -> Option<Button> {
    match data {
        STOP => Some(Button::Stop),
        WATCH => Some(Button::Watch),
        UNWATCH => Some(Button::Unwatch),
        marked => {
            let (mark, listing) = marked.split_once('/')?;
            let mark = match mark {
                LIKED => Mark::Liked,
                DISLIKED => Mark::Disliked,
                _ => return None,
            };
            Some(Button::Mark {
                listing: ListingNumber::new(listing.parse().ok()?),
                mark,
            })
        }
    }
}

fn day(at: time::OffsetDateTime) -> String {
    let date = at.to_offset(LOCAL_TIME).date();
    let month = date.month().to_string();
    format!("{} {}", date.day(), &month[..3])
}

fn photo_block(photo: &Photo) -> Block {
    Block::Photo(telegram_bot::messages::Upload::new(
        photo.name(),
        photo.media_type(),
        photo.bytes().to_vec(),
    ))
}

fn source_link(claim: &Claim) -> Span {
    Span::Link {
        text: claim.who().to_owned(),
        url: claim.url().to_owned(),
    }
}

pub fn task_page(live: &TaskLive) -> Page {
    let task = &live.task;
    match task.state() {
        TaskState::Stopped => {
            return Page::new().with_block(Block::plain(&format!("{}: stopped", task.title())));
        }
        TaskState::Failed => {
            return Page::new().with_block(Block::plain(&format!(
                "{}: I couldn't finish",
                task.title()
            )));
        }
        TaskState::Reported => {
            return Page::new().with_block(Block::plain(&format!("{}: reported", task.title())));
        }
        TaskState::Watching => {
            let until = task.watch_until().map(day).unwrap_or_else(|| "a day".to_owned());
            let cadence = task
                .watch_cadence()
                .map(|cadence| format!(" · {}", cadence.words()))
                .unwrap_or_default();
            let stop = BotButton::press("Stop watching", &button_data(Button::Unwatch));
            return Page::new()
                .with_block(Block::plain(&format!(
                    "{}: 🔔 watching new listings{cadence} · until {until}",
                    task.title()
                )))
                .with_block(Block::Buttons(vec![stop]));
        }
        TaskState::Working | TaskState::Waiting => {}
    }
    let mut tasks = task
        .plan()
        .steps()
        .iter()
        .map(|step| {
            let done = step.mark() == PlanMark::Done;
            let text = match step.mark() {
                PlanMark::Doing => format!("{}…", step.text()),
                PlanMark::Todo | PlanMark::Done => step.text().to_owned(),
            };
            Task::new(&text, done)
        })
        .collect::<Vec<_>>();
    tasks.extend(live.searches.iter().map(|search| search_task(search, live)));
    let progress = match Checklist::new(tasks) {
        Some(checklist) => Block::Checklist(checklist),
        // just started: it has neither planned nor searched yet
        None => Block::plain("Getting started…"),
    };
    let stop = BotButton::press("Stop", &button_data(Button::Stop));

    Page::new()
        .with_block(Block::Heading(task.title().to_owned()))
        .with_block(progress)
        .with_block(Block::Buttons(vec![stop]))
}

fn search_task(search: &TaskSearch, live: &TaskLive) -> Task {
    let what = match search.sought() {
        Sought::Listings { name, .. } => name.to_owned(),
        Sought::Market { segment } => format!("Market of {}", segment_words(segment.json())),
        Sought::Report { about, .. } => format!("What people say of {about}"),
    };
    let sources = search
        .sources()
        .iter()
        .filter(|source| {
            !matches!(
                source.state(),
                SourceState::NotForThis { .. } | SourceState::Asked
            )
        })
        .map(|source| {
            let count = live
                .counts
                .iter()
                .find(|(order, cp, _)| *order == search.order() && cp == source.counterparty())
                .map_or(0, |(_, _, c)| *c);
            let title = source.title();
            let state = match (search.sought(), source.state()) {
                (_, SourceState::Looking) if count > 0 => format!("{count} so far…"),
                (_, SourceState::Looking) => "looking…".to_owned(),
                (Sought::Listings { .. }, SourceState::Done) if count > 0 => {
                    format!("{count} found")
                }
                (Sought::Listings { .. }, SourceState::Done) => "nothing".to_owned(),
                (Sought::Market { .. }, SourceState::Done) => "told".to_owned(),
                (Sought::Report { .. }, SourceState::Done) => "read".to_owned(),
                (_, SourceState::Failing { .. }) => "trying again…".to_owned(),
                (_, SourceState::Asked | SourceState::NotForThis { .. }) => String::new(),
            };
            format!("{title}: {state}")
        })
        .collect::<Vec<_>>();
    let summary = match sources.as_slice() {
        [] => "asking…".to_owned(),
        sources => sources.join(", "),
    };
    Task::new(&format!("{what}: {summary}"), search.is_done())
}

fn segment_words(json: &str) -> String {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return json.to_owned();
    };
    let Some(want) = value.get("want").and_then(serde_json::Value::as_str) else {
        return json.to_owned();
    };
    let mut details = Vec::new();
    if let Some(constraints) = value.get("constraints").and_then(serde_json::Value::as_array) {
        for constraint in constraints {
            let key = constraint.get("key").and_then(serde_json::Value::as_str).unwrap_or("");
            let op = constraint.get("op").and_then(serde_json::Value::as_str).unwrap_or("");
            let value = constraint.get("value");
            let written = match (key, op, value) {
                ("year", "between", Some(serde_json::Value::Array(range))) if range.len() == 2 => {
                    format!("{}–{}", range[0], range[1])
                }
                ("year", "gte", Some(v)) => format!("from {v}"),
                ("year", "lte", Some(v)) => format!("up to {v}"),
                (_, "eq", Some(v)) => format!("{key}: {v}"),
                _ => String::new(),
            };
            if !written.is_empty() && !details.contains(&written) {
                details.push(written);
            }
        }
    }
    let mut words = want.to_owned();
    if !details.is_empty() {
        words.push_str(&format!(" ({})", details.join(", ")));
    }
    if let Some(location) = value.get("location").and_then(serde_json::Value::as_str)
        && !words.contains(location)
    {
        words.push_str(&format!(", {location}"));
    }
    words
}

pub fn task_pick_page(
    number: usize,
    pick: &ListingPick,
    listing: &Listing,
    photo: Option<&Photo>,
    with_watch: bool,
) -> Page {
    let price = match (pick.price(), pick.market()) {
        (Some(price), Some(market)) => format!("{price} ({market})"),
        (Some(price), None) => price.to_owned(),
        (None, _) => "no price given".to_owned(),
    };
    let named = Block::plain(&format!("{number}. {} · {price}", pick.name()));
    let score = pick.score().map(|s| Block::plain(&format!("Meets your needs: {}/100", s.value())));
    let judged = pick.judged().iter().map(|judged| {
        let mark = match judged.meets() {
            Meets::Yes => "✓",
            Meets::Partly => "~",
            Meets::No => "✗",
            Meets::Unknown => "?",
        };
        let why = match (judged.meets(), judged.why()) {
            (Meets::Unknown, "") => "nobody says",
            (_, why) => why,
        };
        let line = match why {
            "" => format!("{mark} {}", judged.need().what()),
            why => format!("{mark} {}: {why}", judged.need().what()),
        };
        match judged.source() {
            Some(claim) => {
                Block::Paragraph(vec![Span::Plain(format!("{line} ")), source_link(claim)])
            }
            None => Block::plain(&line),
        }
    });
    let speaks_for = Block::plain(&format!("+ {}", pick.speaks_for()));
    let speaks_against = pick.speaks_against().map(|a| Block::plain(&format!("− {a}")));
    let mut buttons = Vec::new();
    if let Some(url) = listing.url() {
        buttons.push(BotButton::open("Open", url));
    }
    buttons.push(BotButton::press(
        "✅",
        &button_data(Button::Mark {
            listing: listing.number(),
            mark: Mark::Liked,
        }),
    ));
    buttons.push(BotButton::press(
        "❌",
        &button_data(Button::Mark {
            listing: listing.number(),
            mark: Mark::Disliked,
        }),
    ));
    let watch = with_watch.then(|| {
        Block::Buttons(vec![BotButton::press(
            "🔔 Watch for new ones",
            &button_data(Button::Watch),
        )])
    });
    photo
        .map(photo_block)
        .into_iter()
        .chain([named])
        .chain(score)
        .chain(judged)
        .chain([speaks_for])
        .chain(speaks_against)
        .chain([Block::Buttons(buttons)])
        .chain(watch)
        .fold(Page::new(), Page::with_block)
}

pub fn task_listing_page(listing: &Listing, photo: Option<&Photo>) -> Page {
    let title = format!(
        "#{} {} · {}",
        listing.number().value(),
        listing.title(),
        listing.counterparty().as_str()
    );
    let mut buttons = Vec::new();
    if let Some(url) = listing.url() {
        buttons.push(BotButton::open("Open", url));
    }
    buttons.push(BotButton::press(
        "✅",
        &button_data(Button::Mark {
            listing: listing.number(),
            mark: Mark::Liked,
        }),
    ));
    buttons.push(BotButton::press(
        "❌",
        &button_data(Button::Mark {
            listing: listing.number(),
            mark: Mark::Disliked,
        }),
    ));
    photo
        .map(photo_block)
        .into_iter()
        .chain([Block::plain(&title), Block::Buttons(buttons)])
        .fold(Page::new(), Page::with_block)
}

#[cfg(test)]
mod tests {
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::people::TelegramId;
    use shopper_domain::task::{Plan, PlanStep, Task as ShopperTask, TaskId};

    use super::*;

    #[test]
    fn a_task_just_started_says_so_until_it_has_a_plan_to_tick() {
        let john = TelegramId::new(100);
        let asked = MessageId::new(TelegramId::new(1), john, MessageNumber::new(1));
        let started = ShopperTask::new(
            TaskId::new(uuid::Uuid::nil()),
            john,
            "Grey sofa",
            "A grey sofa",
            asked,
        );
        let planned = started.clone().with_plan(Plan::new(vec![
            PlanStep::new("Learn the prices", PlanMark::Done),
            PlanStep::new("Look for sofas", PlanMark::Doing),
        ]));

        let pages = [started, planned].map(|task| {
            task_page(&TaskLive {
                task,
                searches: Vec::new(),
                counts: Vec::new(),
            })
        });

        let page = |progress: Block| {
            Page::new()
                .with_block(Block::Heading("Grey sofa".to_owned()))
                .with_block(progress)
                .with_block(Block::Buttons(vec![BotButton::press("Stop", "stop")]))
        };
        let checklist = Checklist::new(vec![
            Task::new("Learn the prices", true),
            Task::new("Look for sofas…", false),
        ])
        .unwrap();
        assert_eq!(
            pages,
            [
                page(Block::plain("Getting started…")),
                page(Block::Checklist(checklist)),
            ]
        );
    }
}
