use shopper_actions::chat::{Button, Photo, TaskLive};
use shopper_domain::choosing::pick::{Pick, Picked, Role};
use shopper_domain::listing::{Listing, ListingNumber, Mark};
use shopper_domain::search::SourceState;
use shopper_domain::task::{PlanMark, Task as ShopperTask, TaskState};
use shopper_domain::task_report::ReportBody;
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
        TaskState::Reported => return ended("✅", phrases.reported),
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

// a heading in bold with a point a line under it, or nothing when there are none
fn points(heading: &str, lines: &[String]) -> Vec<Block> {
    if lines.is_empty() {
        return Vec::new();
    }
    let lines = lines.iter().map(|line| vec![Span::Plain(line.clone())]);

    vec![
        Block::Paragraph(vec![Span::Bold(heading.to_owned())]),
        Block::List(lines.collect()),
    ]
}

// the card of an offer a report tells of, or nothing when it tells of no such offer
pub fn told_page(body: &ReportBody, listing: &Listing, photo: Option<&Photo>) -> Option<Page> {
    match body {
        ReportBody::Words(_) => None,
        ReportBody::Pick(pick) => {
            pick.offer(listing.number()).map(|offer| picked_page(pick, offer, listing, photo))
        }
    }
}

fn picked_page(pick: &Pick, offer: &Picked, listing: &Listing, photo: Option<&Photo>) -> Page {
    let phrases = Phrases::beside(pick.words());
    let is_last = pick.offers().last().is_some_and(|last| last.listing() == offer.listing());

    let role = match offer.role() {
        Role::Take => format!("🏆 {}", phrases.take),
        Role::Nearest => format!("🔎 {}", phrases.nearest),
        Role::Next => format!("🥈 {}", phrases.next),
        Role::AskFirst => format!("💬 {}", phrases.ask_first),
    };
    let heading = Block::Heading(format!("{role}: {}", offer.name()));
    let price = offer.price().map(|price| phrases.money(price));
    let price = Block::Paragraph(vec![
        Span::Plain("💰 ".to_owned()),
        Span::Bold(price.unwrap_or_else(|| phrases.no_price.to_owned())),
    ]);
    let usual_price = offer.usual_price().map(|usual| {
        let usual = phrases.money(&usual);
        Block::plain(&format!("⚖️ {} {usual}", phrases.such_ask))
    });
    let cost_a_year = offer.cost_a_year().map(|cost| {
        let cost = phrases.money(&cost);
        Block::plain(&format!("📉 {} {cost}", phrases.a_year))
    });

    let seen = Block::plain(&format!("👀 {}: {}", phrases.seen, pick.seen()));
    let unfinished = (!pick.unfinished().is_empty()).then(|| {
        let unfinished = pick.unfinished().join(", ");
        Block::plain(&format!("⏳ {}: {unfinished}", phrases.unfinished))
    });
    let chosen_from = is_last.then(|| Block::Fold {
        summary: format!("🔎 {}", phrases.how_chosen),
        blocks: [Some(seen), unfinished].into_iter().flatten().collect(),
    });
    let watch = is_last.then(|| {
        let watch = BotButton::press(phrases.watch, &button_data(Button::Watch));
        Block::Buttons(vec![watch])
    });

    photo
        .map(photo_block)
        .into_iter()
        .chain([heading, price])
        .chain(usual_price)
        .chain(cost_a_year)
        .chain(points(&format!("✅ {}", phrases.pros), offer.speaks_for()))
        .chain(points(
            &format!("⚠️ {}", phrases.cons),
            offer.speaks_against(),
        ))
        .chain(points(&format!("❓ {}", phrases.to_ask), offer.to_ask()))
        .chain(chosen_from)
        .chain([Block::Buttons(listing_buttons(listing, phrases))])
        .chain(watch)
        .fold(Page::new(), Page::with_block)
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

// the chat agent's own words: a paragraph a line, what it puts between ** in bold, and its "- " lines a list. None when they
// are plain, and go as any message does
pub fn words_page(words: &str) -> Option<Page> {
    const POINT: &str = "- ";
    const BOLD: &str = "**";

    let is_point = |line: &str| line.trim_start().starts_with(POINT);
    if !words.contains(BOLD) && !words.lines().any(is_point) {
        return None;
    }

    let spans = |line: &str| {
        let parts = line.split(BOLD).enumerate().filter(|(_, part)| !part.is_empty());
        let spans = parts.map(|(index, part)| match index % 2 {
            0 => Span::Plain(part.to_owned()),
            _ => Span::Bold(part.to_owned()),
        });

        spans.collect::<Vec<_>>()
    };

    let mut blocks = Vec::new();
    for line in words.lines().map(str::trim).filter(|line| !line.is_empty()) {
        match (line.strip_prefix(POINT), blocks.last_mut()) {
            (Some(point), Some(Block::List(points))) => points.push(spans(point)),
            (Some(point), _) => blocks.push(Block::List(vec![spans(point)])),
            (None, _) => blocks.push(Block::Paragraph(spans(line))),
        }
    }

    Some(blocks.into_iter().fold(Page::new(), Page::with_block))
}

#[cfg(test)]
mod tests {
    use shopper_domain::buying::offer::{Currency, Money};
    use shopper_domain::buying::value::Number;
    use shopper_domain::listing::{FindingPlace, ItemId};
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::people::TelegramId;
    use shopper_domain::search::{CounterpartyId, OrderId};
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
    fn a_picked_offer_is_laid_out_in_the_language_of_the_advice_and_only_the_last_may_be_watched() {
        let shop = CounterpartyId::new("big-shop");
        let listing = |number: u32| {
            let found = FindingPlace::new(OrderId::new(uuid::Uuid::nil()), u64::from(number));
            let item = ItemId::found(&shop, None, found);
            let task = TaskId::new(uuid::Uuid::nil());

            Listing::new(
                task,
                ListingNumber::new(number),
                item,
                shop.clone(),
                found,
                "Sofa",
                None,
            )
        };
        let aed = Money::new(Number::new(27000.0), Currency::new("AED"));
        let take = Picked::new(ListingNumber::new(1), Role::Take, "Sofa Alpha")
            .priced(Some(aed))
            .estimated_at(Some(Number::new(30000.0)), Some(Number::new(1200.0)))
            .argued(vec!["It lasts".to_owned()], Vec::new(), Vec::new());
        let ask = Picked::new(ListingNumber::new(2), Role::AskFirst, "Sofa Beta").argued(
            Vec::new(),
            vec!["It is worn".to_owned()],
            vec!["What it smells of".to_owned()],
        );
        let pick = Pick::new(
            "Take the Alpha",
            vec![take, ask],
            100,
            vec!["Big shop".to_owned()],
        );
        let body = ReportBody::Pick(pick);

        let pages = [1, 2, 3].map(|number| told_page(&body, &listing(number), None));

        let pages = pages.map(|page| page.map(|page| lines(page.blocks())).unwrap_or_default());
        assert_eq!(
            pages.map(|page| page.join("\n")),
            [
                "# 🏆 Take it: Sofa Alpha\n💰 **27,000 AED**\n⚖️ Such offers ask 30,000 AED\n📉 A year with it 1,200 AED\n\
                 **✅ Why this one**\n- It lasts\n[👍] [👎]",
                "# 💬 Ask about it first: Sofa Beta\n💰 **no price given**\n**⚠️ What you give up**\n- It is worn\n\
                 **❓ Ask before paying**\n- What it smells of\n> 🔎 How it was chosen\n  👀 Offers looked at: 100\n  \
                 ⏳ Not looked through to the end: Big shop\n[👍] [👎]\n[🔔 Watch for a better one]",
                "",
            ]
        );
    }

    #[test]
    fn an_answers_bold_and_points_are_laid_out_and_plain_words_go_as_they_are() {
        let words =
            "Take the **Alpha**, 900 AED:\n- 🛋 it is soft\n- 📍 and near\n\nAsk what it smells of.";

        let page = words_page(words).unwrap();

        assert_eq!(
            lines(page.blocks()),
            [
                "Take the **Alpha**, 900 AED:",
                "- 🛋 it is soft",
                "- 📍 and near",
                "Ask what it smells of.",
            ]
        );
        assert_eq!(words_page("Looking for sofas.\nI'll be back."), None);
    }
}
