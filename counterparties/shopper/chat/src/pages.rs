use shopper_actions::chat::{Button, Photo, TaskLive};
use shopper_domain::listing::{Listing, ListingNumber, Mark};
use shopper_domain::search::SourceState;
use shopper_domain::task::{PlanMark, Task as ShopperTask, TaskState};
use shopper_domain::task_search::{Sought, TaskSearch};
use telegram_bot::messages::Button as BotButton;
use telegram_bot::pages::{Block, Checklist, Page, Span, Task};
use time::macros::offset;

use crate::phrases::Phrases;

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

    format!("{:02}.{:02}", date.day(), u8::from(date.month()))
}

fn photo_block(photo: &Photo) -> Block {
    Block::Photo(telegram_bot::messages::Upload::new(
        photo.name(),
        photo.media_type(),
        photo.bytes().to_vec(),
    ))
}

pub fn task_page(live: &TaskLive) -> Page {
    let task = &live.task;
    let phrases = Phrases::beside(task.title());
    let ended = |mark: &str, how: &str| {
        let words = vec![
            Span::Plain(format!("{mark} ")),
            Span::Bold(task.title().to_owned()),
            Span::Plain(format!(" · {how}")),
        ];

        Page::new().with_block(Block::Paragraph(words))
    };

    match task.state() {
        TaskState::Stopped => return ended("⏹", phrases.stopped),
        TaskState::Failed => return ended("⚠️", phrases.failed),
        TaskState::Reported => {
            let done = ended("✅", phrases.reported);
            let looked = live.searches.iter().any(|search| match search.sought() {
                Sought::Listings { .. } => true,
                Sought::Report { .. } => false,
            });
            if !looked {
                return done;
            }
            let watch = BotButton::press(phrases.watch, &button_data(Button::Watch));

            return done.with_block(Block::Buttons(vec![watch]));
        }
        TaskState::Watching => {
            let cadence = task.watch_cadence().map(|cadence| phrases.cadence(cadence).to_owned());
            let until = task.watch_until().map(|until| format!("{} {}", phrases.until, day(until)));
            let how = [Some(phrases.watching.to_owned()), cadence, until];
            let how = how.into_iter().flatten().collect::<Vec<_>>().join(" · ");
            let stop = BotButton::press(phrases.stop_watching, &button_data(Button::Unwatch));

            return ended("🔔", &how).with_block(Block::Buttons(vec![stop]));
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
    tasks.extend(live.searches.iter().map(|search| search_task(search, live, phrases)));
    let progress = match Checklist::new(tasks) {
        Some(checklist) => Block::Checklist(checklist),
        // just started: it has neither planned nor searched yet
        None => Block::plain(phrases.starting),
    };
    let stop = BotButton::press(phrases.stop, &button_data(Button::Stop));

    Page::new()
        .with_block(Block::Heading(format!("🔎 {}", task.title())))
        .with_block(progress)
        .with_block(Block::Buttons(vec![stop]))
}

fn search_task(search: &TaskSearch, live: &TaskLive, phrases: &Phrases) -> Task {
    let what = match search.sought() {
        Sought::Listings { name, .. } => name.to_owned(),
        Sought::Report { about, .. } => format!("{} {about}", phrases.reviews),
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
                (_, SourceState::Looking) if count > 0 => format!("{} {count}…", phrases.so_far),
                (_, SourceState::Looking) => phrases.looking.to_owned(),
                (Sought::Listings { .. }, SourceState::Done) if count > 0 => count.to_string(),
                (Sought::Listings { .. }, SourceState::Done) => phrases.nothing.to_owned(),
                (Sought::Report { .. }, SourceState::Done) => phrases.read.to_owned(),
                (_, SourceState::Failing { .. }) => phrases.trying_again.to_owned(),
                (_, SourceState::Asked | SourceState::NotForThis { .. }) => String::new(),
            };
            format!("{title}: {state}")
        })
        .collect::<Vec<_>>();
    let summary = match sources.as_slice() {
        [] => phrases.asking.to_owned(),
        sources => sources.join(", "),
    };
    Task::new(&format!("{what}: {summary}"), search.is_done())
}

fn listing_buttons(listing: &Listing, phrases: &Phrases) -> Vec<BotButton> {
    let mark = |label: &str, mark: Mark| {
        let button = Button::Mark {
            listing: listing.number(),
            mark,
        };

        BotButton::press(label, &button_data(button))
    };
    let open = listing.url().map(|url| BotButton::open(phrases.open, url));

    open.into_iter().chain([mark("👍", Mark::Liked), mark("👎", Mark::Disliked)]).collect()
}

pub fn task_listing_page(task: &ShopperTask, listing: &Listing, photo: Option<&Photo>) -> Page {
    let phrases = Phrases::beside(task.title());
    let price = listing.offer().price().map(|price| {
        Block::Paragraph(vec![
            Span::Plain("💰 ".to_owned()),
            Span::Bold(phrases.money(price)),
        ])
    });
    let place = format!(
        "#{} · {}",
        listing.number().value(),
        listing.counterparty().as_str()
    );

    photo
        .map(photo_block)
        .into_iter()
        .chain([Block::Heading(listing.title().to_owned())])
        .chain(price)
        .chain([
            Block::Footer(place),
            Block::Buttons(listing_buttons(listing, phrases)),
        ])
        .fold(Page::new(), Page::with_block)
}

// the chat agent's own words: a paragraph a line, what it puts between ** in bold, [words](address) a link, and its "- "
// lines a list. None when they are plain, and go as any message does
pub fn words_page(words: &str) -> Option<Page> {
    const POINT: &str = "- ";

    let mut blocks = Vec::new();
    for line in words.lines().map(str::trim).filter(|line| !line.is_empty()) {
        match (line.strip_prefix(POINT), blocks.last_mut()) {
            (Some(point), Some(Block::List(points))) => points.push(spans(point)),
            (Some(point), _) => blocks.push(Block::List(vec![spans(point)])),
            (None, _) => blocks.push(Block::Paragraph(spans(line))),
        }
    }

    let is_plain = blocks.iter().all(|block| match block {
        Block::Paragraph(spans) => spans.iter().all(|span| match span {
            Span::Plain(_) => true,
            Span::Bold(_) | Span::Italic(_) | Span::Link { .. } => false,
        }),
        Block::Heading(_)
        | Block::Footer(_)
        | Block::List(_)
        | Block::Fold { .. }
        | Block::Buttons(_)
        | Block::Checklist(_)
        | Block::Photo(_)
        | Block::Divider => false,
    });
    if is_plain {
        return None;
    }

    Some(blocks.into_iter().fold(Page::new(), Page::with_block))
}

// a link stays one inside bold, though it is not drawn bold
fn spans(line: &str) -> Vec<Span> {
    const BOLD: &str = "**";

    let mut spans = Vec::new();
    for (index, part) in line.split(BOLD).enumerate() {
        let said = |text: &str| match index % 2 {
            0 => Span::Plain(text.to_owned()),
            _ => Span::Bold(text.to_owned()),
        };

        let mut rest = part;
        while let Some((before, text, url, after)) = first_link(rest) {
            if !before.is_empty() {
                spans.push(said(before));
            }
            spans.push(Span::Link {
                text: text.to_owned(),
                url: url.to_owned(),
            });
            rest = after;
        }
        if !rest.is_empty() {
            spans.push(said(rest));
        }
    }

    spans
}

// what comes before the first [words](address), its words, its address, and what comes after it
fn first_link(line: &str) -> Option<(&str, &str, &str, &str)> {
    let (opening, rest) = line.split_once("](http")?;
    let (before, text) = opening.rsplit_once('[')?;
    let address = &line[line.len() - rest.len() - "http".len()..];
    let (url, after) = address.split_once(')')?;

    Some((before, text, url, after))
}

#[cfg(test)]
mod tests {
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::people::TelegramId;
    use shopper_domain::task::{Plan, PlanStep, TaskId};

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
                .with_block(Block::Heading("🔎 Grey sofa".to_owned()))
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

    fn text(spans: &[Span]) -> String {
        let texts = spans.iter().map(|span| match span {
            Span::Plain(text) => text.clone(),
            Span::Bold(text) => format!("**{text}**"),
            Span::Italic(text) => format!("_{text}_"),
            Span::Link { text, url } => format!("[{text}]({url})"),
        });

        texts.collect()
    }

    // a page as its reader sees it, a line for each line of it
    fn lines(blocks: &[Block]) -> Vec<String> {
        let lines = blocks.iter().flat_map(|block| match block {
            Block::Heading(text) => vec![format!("# {text}")],
            Block::Paragraph(spans) => vec![text(spans)],
            Block::Footer(text) => vec![format!("^ {text}")],
            Block::List(points) => {
                points.iter().map(|spans| format!("- {}", text(spans))).collect()
            }
            Block::Fold { summary, blocks } => {
                let folded = lines(blocks).into_iter().map(|line| format!("  {line}"));

                [format!("> {summary}")].into_iter().chain(folded).collect()
            }
            Block::Buttons(buttons) => {
                let labels = buttons.iter().map(|button| format!("[{}]", button.text()));

                vec![labels.collect::<Vec<_>>().join(" ")]
            }
            Block::Checklist(_) | Block::Photo(_) | Block::Divider => vec!["…".to_owned()],
        });

        lines.collect()
    }

    #[test]
    fn an_answers_bold_points_and_links_are_laid_out_and_plain_words_go_as_they_are() {
        let words = "Take the **Alpha**, 900 AED:\n- 🛋 it is soft\n- 📍 see [the ad](https://shop.test/1), it is near\n\n\
                     **2. [Beta](https://shop.test/2) · 800 AED**\nAsk [what] it smells of.";

        let page = words_page(words).unwrap();

        assert_eq!(
            lines(page.blocks()),
            [
                "Take the **Alpha**, 900 AED:",
                "- 🛋 it is soft",
                "- 📍 see [the ad](https://shop.test/1), it is near",
                "**2. **[Beta](https://shop.test/2)** · 800 AED**",
                "Ask [what] it smells of.",
            ]
        );
        assert_eq!(words_page("Looking for sofas.\nI'll be back."), None);
    }
}
