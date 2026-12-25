use std::cmp::Reverse;

use shopper_actions::chat::{Button, Photo, TaskLive};
use shopper_domain::buying::advice::{Advice, Advised, Verdict};
use shopper_domain::buying::criteria::{Concern, Score};
use shopper_domain::buying::dossier::{Known, Origin};
use shopper_domain::buying::value::Variable;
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

// what is said, and the page it is from, when it is from one
fn sourced(said: &str, known: &Known, phrases: &Phrases) -> Vec<Span> {
    match known.origin() {
        Origin::Kind { source, .. } => vec![
            Span::Plain(format!("{said} · ")),
            Span::Link {
                text: phrases.source.to_owned(),
                url: source.url().to_owned(),
            },
        ],
        Origin::Offer | Origin::Check { .. } | Origin::Seller { .. } | Origin::WorkedOut => {
            vec![Span::Plain(said.to_owned())]
        }
    }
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

// the card of an offer a report tells of, however it was chosen, or nothing when it tells of no such offer
pub fn told_page(body: &ReportBody, listing: &Listing, photo: Option<&Photo>) -> Option<Page> {
    match body {
        ReportBody::Words(_) => None,
        ReportBody::Advice(advice) => {
            advice.offer(listing.number()).map(|offer| advised_page(advice, offer, listing, photo))
        }
        ReportBody::Pick(pick) => {
            pick.offer(listing.number()).map(|offer| picked_page(pick, offer, listing, photo))
        }
    }
}

// an offer an agent chose by its own judgement, which has no score to unfold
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

// an offer as it was advised, to be read at a glance: what it is and asks, why it, what it costs its person and what to ask
// first. What its score is made of, whose word that is and how it was chosen are folded under it
fn advised_page(
    advice: &Advice,
    offer: &Advised,
    listing: &Listing,
    photo: Option<&Photo>,
) -> Page {
    let phrases = Phrases::beside(advice.words());
    let offers = advice.offers();
    let is_last = offers.last().is_some_and(|last| last.listing() == offer.listing());
    let is_ask = advice.ask_first().is_some_and(|ask| ask.listing() == offer.listing());
    let is_lead = match advice.verdict() {
        Verdict::Take { lead, .. } => lead.listing() == offer.listing(),
        Verdict::NothingYet { .. } => false,
    };

    let role = match advice.verdict() {
        _ if is_ask => format!("💬 {}", phrases.ask_first),
        Verdict::Take { .. } if is_lead => format!("🏆 {}", phrases.take),
        Verdict::Take { .. } => format!("🥈 {}", phrases.next),
        Verdict::NothingYet { .. } => format!("🔎 {}", phrases.nearest),
    };
    let heading = Block::Heading(format!("{role}: {}", offer.name()));

    let price = offer.price().map(|price| phrases.money(price));
    let price = price.unwrap_or_else(|| phrases.no_price.to_owned());
    let price = Block::Paragraph(vec![
        Span::Plain("💰 ".to_owned()),
        Span::Bold(price),
        Span::Plain(format!(" · ⭐ {}/100", offer.score().value())),
    ]);

    let fair = offer.fair_price().map(|fair| {
        let fair = phrases.money(fair);
        Block::plain(&format!("⚖️ {} {fair}", phrases.such_ask))
    });
    let lost = offer.loss_a_year().map(|loss| phrases.money(loss));
    let a_year = offer.cost_a_year().map(|cost| {
        let lost = lost.map(|lost| format!(", {} {lost}", phrases.of_it_lost));
        let cost = phrases.money(cost);

        Block::plain(&format!(
            "📉 {} {cost}{}",
            phrases.a_year,
            lost.unwrap_or_default()
        ))
    });

    let part_name = |variable: &Variable| {
        let named = offer.place().parts().iter().find(|part| part.variable() == variable);

        named.map_or_else(|| variable.words(), |part| part.name().to_owned())
    };
    let only_if = offer.only_if().iter().map(part_name).collect::<Vec<_>>().join(", ");
    let only_if = (!only_if.is_empty()).then(|| {
        let hangs_on = match is_ask {
            true => format!(
                "🔑 {} ({}/100){}: ",
                phrases.would_lead,
                offer.at_best().value(),
                phrases.if_answered
            ),
            false => format!("🔑 {}: ", phrases.only_if),
        };

        Block::Paragraph(vec![Span::Plain(hangs_on), Span::Bold(only_if)])
    });

    let supports = advice.rests_on().iter().filter(|_| is_lead);
    let rests_on = supports.map(|support| {
        let said = format!(
            "🔗 {}: {} {} {} {} ({})",
            phrases.leads_while,
            part_name(support.variable()),
            phrases.value(support.known().value()),
            phrases.against,
            phrases.value(support.of_other().value()),
            support.other_kind()
        );

        Block::Paragraph(sourced(&said, support.known(), phrases))
    });

    let watch = is_last.then(|| {
        let watch = BotButton::press(phrases.watch, &button_data(Button::Watch));
        Block::Buttons(vec![watch])
    });

    photo
        .map(photo_block)
        .into_iter()
        .chain([heading, price])
        .chain(fair)
        .chain(a_year)
        .chain(only_if)
        .chain(points(&format!("✅ {}", phrases.pros), offer.speaks_for()))
        .chain(points(
            &format!("⚠️ {}", phrases.cons),
            offer.speaks_against(),
        ))
        .chain(points(&format!("❓ {}", phrases.to_ask), offer.to_ask()))
        .chain(rests_on)
        .chain([score_fold(offer, phrases)])
        .chain(is_last.then(|| choice_fold(advice, phrases)))
        .chain([Block::Buttons(listing_buttons(listing, phrases))])
        .chain(watch)
        .fold(Page::new(), Page::with_block)
}

// how it does on each thing the purchase is decided by, and whose word that is
fn score_fold(offer: &Advised, phrases: &Phrases) -> Block {
    const GOOD: u32 = 67;
    const FAIR: u32 = 34;

    let parts = offer.place().parts().iter().map(|part| {
        let mark = match part.worth().map(Score::value) {
            Some(GOOD..) => "🟢",
            Some(FAIR..) => "🟡",
            Some(_) => "🔴",
            None => "⚪",
        };
        let line = |value: &str| format!("{mark} {}: {value}", part.name());

        let spans = match part.known() {
            Some(known) => sourced(&line(&phrases.value(known.value())), known, phrases),
            None => vec![Span::Plain(line(phrases.nobody_says))],
        };
        Block::Paragraph(spans)
    });

    Block::Fold {
        summary: format!("📊 {}: {}/100", phrases.why_score, offer.score().value()),
        blocks: parts.collect(),
    }
}

// what it was chosen from and by, and what that leaves out
fn choice_fold(advice: &Advice, phrases: &Phrases) -> Block {
    let kept_out = advice.kept_out().iter().map(|(_, count)| count).sum::<usize>();
    let seen = format!(
        "{}: {}, {}: {kept_out}, {} {}/100",
        phrases.seen,
        advice.seen(),
        phrases.ruled_out,
        phrases.good_from,
        advice.bar().value()
    );
    let unfinished = (!advice.unfinished().is_empty()).then(|| {
        format!(
            "⏳ {}: {}",
            phrases.unfinished,
            advice.unfinished().join(", ")
        )
    });

    let mut counted = advice.judged_by().to_vec();
    counted.retain(|(_, share)| *share > 0);
    counted.sort_by_key(|(_, share)| Reverse(*share));
    let counted = counted.iter();
    let counted = counted.map(|(concern, share)| format!("{} {share}%", phrases.concern(*concern)));
    let counted = format!(
        "⚖️ {}: {}",
        phrases.counted,
        counted.collect::<Vec<_>>().join(", ")
    );

    // each is a name, and why it isn't counted
    let left_open = advice.left_open().iter().map(|open| match open.split_once(": ") {
        Some((name, why)) => {
            let concern = Concern::named(name).map(|concern| phrases.concern(concern).to_owned());

            format!(
                "{}: {why}",
                concern.unwrap_or_else(|_| name.replace('_', " "))
            )
        }
        None => open.clone(),
    });
    let left_open = points(
        &format!("🙈 {}", phrases.not_counted),
        &left_open.collect::<Vec<_>>(),
    );

    let blocks = [Some(format!("👀 {seen}")), unfinished, Some(counted)].into_iter().flatten();
    Block::Fold {
        summary: format!("🔎 {}", phrases.how_chosen),
        blocks: blocks.map(|line| Block::plain(&line)).chain(left_open).collect(),
    }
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
    use shopper_domain::buying::condition::{Condition, Test};
    use shopper_domain::buying::kind::{KindName, Source};
    use shopper_domain::buying::offer::{Currency, Money};
    use shopper_domain::buying::prospects::Support;
    use shopper_domain::buying::ranking::{Part, Place};
    use shopper_domain::buying::value::{Number, Value};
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
    fn an_advised_offer_is_laid_out_in_the_language_of_the_advice_with_its_figures_folded() {
        let aed = |amount: f64| Money::new(Number::new(amount), Currency::new("AED"));
        let told = |lasts: f64| {
            let source = Source::new("Lasts for years", "https://alpha.test");
            let name = KindName::new("Диван Альфа");

            Known::new(Value::number(lasts), Origin::Kind { name, source })
        };
        let lasts = Variable::new("lasts");
        let parts = vec![
            Part::restored(lasts.clone(), 60, Some(told(9.5)), Some(Score::new(95)))
                .with_name("срок службы"),
            Part::restored(
                Variable::new("width_cm"),
                20,
                Some(Known::new(Value::number(12000.0), Origin::Offer)),
                Some(Score::new(50)),
            ),
            Part::restored(
                Variable::new("washable"),
                10,
                Some(Known::new(Value::Flag(false), Origin::Offer)),
                Some(Score::new(0)),
            )
            .with_name("можно стирать"),
            Part::restored(Variable::new("smells"), 10, None, None).with_name("запах"),
        ];
        let torn = Condition::new(Variable::new("torn"), Test::NoneOf(vec![Value::Flag(true)]));
        let place = Place::restored(ListingNumber::new(7), parts, vec![torn], Vec::new(), true);
        let lead = Advised::restored(
            "Диван Альфа",
            vec!["Прослужит дольше других".to_owned()],
            vec!["Его нельзя стирать".to_owned()],
            vec!["Чем он пахнет".to_owned()],
            Some(aed(27000.0)),
            Some(aed(30000.0)),
            Some(aed(900.0)),
            Some(aed(1200.0)),
            place,
            vec![Variable::new("smells")],
        );
        let advice = Advice::restored(
            "Берите Альфу",
            Verdict::Take {
                lead,
                runner_up: None,
            },
            None,
            vec![Support::restored(
                lasts,
                told(9.5),
                ListingNumber::new(8),
                "Диван Бета",
                told(7.0),
            )],
            Score::new(60),
            vec![
                (Concern::Fit, 0),
                (Concern::Past, 10),
                (Concern::Failure, 90),
            ],
            100,
            vec![("слишком дорого".to_owned(), 40)],
            vec!["Big shop".to_owned()],
            vec!["fit: подойдёт любой".to_owned()],
        );
        let shop = CounterpartyId::new("big-shop");
        let found = FindingPlace::new(OrderId::new(uuid::Uuid::nil()), 1);
        let listing = Listing::new(
            TaskId::new(uuid::Uuid::nil()),
            ListingNumber::new(7),
            ItemId::found(&shop, None, found),
            shop,
            found,
            "Sofa Alpha",
            Some("https://example.com/7"),
        );

        let page = advised_page(&advice, advice.offers()[0], &listing, None);

        assert_eq!(
            lines(page.blocks()),
            [
                "# 🏆 Берите: Диван Альфа",
                "💰 **27\u{a0}000 AED** · ⭐ 70/100",
                "⚖️ Обычно просят 30\u{a0}000 AED",
                "📉 Год обойдётся в 1\u{a0}200 AED, из них потеря в цене 900 AED",
                "🔑 Берите, только если продавец хорошо ответит про: **запах**",
                "**✅ Почему этот**",
                "- Прослужит дольше других",
                "**⚠️ Чем придётся поступиться**",
                "- Его нельзя стирать",
                "**❓ Спросить до оплаты**",
                "- Чем он пахнет",
                "🔗 Впереди только благодаря одному: срок службы 9.5 против 7 (Диван Бета) · [источник](https://alpha.test)",
                "> 📊 Из чего оценка: 70/100",
                "  🟢 срок службы: 9.5 · [источник](https://alpha.test)",
                "  🟡 width cm: 12\u{a0}000",
                "  🔴 можно стирать: нет",
                "  ⚪ запах: не указано",
                "> 🔎 Как выбирал",
                "  👀 Просмотрено: 100, отсеяно: 40, годится от 60/100",
                "  ⏳ Просмотрены не до конца: Big shop",
                "  ⚖️ Что учитывалось: надёжность 90%, история 10%",
                "  **🙈 Не учтено**",
                "  - удобство: подойдёт любой",
                "[Открыть] [👍] [👎]",
                "[🔔 Следить, не появится ли лучше]",
            ]
        );
    }

    #[test]
    fn a_picked_offer_is_laid_out_like_any_other_with_no_score_and_only_the_last_may_be_watched() {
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
