use std::collections::HashMap;

use shopper_actions::chat::{Button, Photo, TaskLive};
use shopper_domain::candidate::{CandidateNumber, Mark};
use shopper_domain::listing::Listing;
use shopper_domain::needs::Meets;
use shopper_domain::report::Claim;
use shopper_domain::search::SourceState;
use shopper_domain::task::{PlanMark, TaskState};
use shopper_domain::task_picks::ListingPick;
use shopper_domain::task_search::{Sought, TaskSearch};
use telegram_bot::messages::Button as BotButton;
use telegram_bot::pages::{Block, Page, Span, Task};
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
        Button::Mark { candidate, mark } => {
            let mark = match mark {
                Mark::Liked => LIKED,
                Mark::Disliked => DISLIKED,
            };
            format!("{mark}/{}", candidate.value())
        }
    }
}

pub fn pressed_button(data: &str) -> Option<Button> {
    match data {
        STOP => Some(Button::Stop),
        WATCH => Some(Button::Watch),
        UNWATCH => Some(Button::Unwatch),
        marked => {
            let (mark, candidate) = marked.split_once('/')?;
            let mark = match mark {
                LIKED => Mark::Liked,
                DISLIKED => Mark::Disliked,
                _ => return None,
            };
            Some(Button::Mark {
                candidate: CandidateNumber::new(candidate.parse().ok()?),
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
            let stop = BotButton::press("Stop watching", &button_data(Button::Unwatch));
            return Page::new()
                .with_block(Block::plain(&format!(
                    "{}: 🔔 watching new listings · until {until}",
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
    let stop = BotButton::press("Stop", &button_data(Button::Stop));
    Page::new()
        .with_block(Block::Heading(task.title().to_owned()))
        .with_block(Block::Checklist(tasks))
        .with_block(Block::Buttons(vec![stop]))
}

fn search_task(search: &TaskSearch, live: &TaskLive) -> Task {
    let what = match search.sought() {
        Sought::Listings { name, .. } => format!("Looking for {name}"),
        Sought::Market { segment } => format!("Reading the market of {}", segment.json()),
        Sought::Report { about, .. } => format!("Reading what people say of {about}"),
    };
    let sources = search
        .sources()
        .iter()
        .map(|source| {
            let count = live
                .counts
                .iter()
                .find(|(order, cp, _)| *order == search.order() && cp == source.counterparty())
                .map_or(0, |(_, _, c)| *c);
            let title = source.title();
            match source.state() {
                SourceState::Asked => format!("{title}: asked"),
                SourceState::Looking if count > 0 => format!("{title}: {count} so far…"),
                SourceState::Looking => format!("{title}: looking…"),
                SourceState::Done if count > 0 => format!("{title}: {count} found"),
                SourceState::Done => format!("{title}: nothing"),
                SourceState::Failing { .. } => format!("{title}: can't be read, trying again…"),
                SourceState::NotForThis { .. } => format!("{title}: not here"),
            }
        })
        .collect::<Vec<_>>();
    let text = match sources.as_slice() {
        [] => format!("{what}…"),
        s => format!("{what}: {}", s.join(", ")),
    };
    Task::new(&text, search.is_done())
}

pub fn task_pick_page(
    number: usize,
    pick: &ListingPick,
    listing: Option<&Listing>,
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
    let candidate = CandidateNumber::new(pick.listing().value());
    let buttons = listing.map(|listing| {
        let mut buttons = Vec::new();
        if let Some(url) = listing.url() {
            buttons.push(BotButton::open("Open", url));
        }
        buttons.push(BotButton::press(
            "✅",
            &button_data(Button::Mark {
                candidate,
                mark: Mark::Liked,
            }),
        ));
        buttons.push(BotButton::press(
            "❌",
            &button_data(Button::Mark {
                candidate,
                mark: Mark::Disliked,
            }),
        ));
        Block::Buttons(buttons)
    });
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
        .chain(buttons)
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
    let candidate = CandidateNumber::new(listing.number().value());
    let mut buttons = Vec::new();
    if let Some(url) = listing.url() {
        buttons.push(BotButton::open("Open", url));
    }
    buttons.push(BotButton::press(
        "✅",
        &button_data(Button::Mark {
            candidate,
            mark: Mark::Liked,
        }),
    ));
    buttons.push(BotButton::press(
        "❌",
        &button_data(Button::Mark {
            candidate,
            mark: Mark::Disliked,
        }),
    ));
    photo
        .map(photo_block)
        .into_iter()
        .chain([Block::plain(&title), Block::Buttons(buttons)])
        .fold(Page::new(), Page::with_block)
}

#[allow(dead_code)]
fn _buttons(_: &HashMap<(), ()>) {}
