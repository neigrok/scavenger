use shopper_actions::chat::{Button, Photo, TaskLive};
use shopper_domain::buying::advice::{Advice, Advised, Verdict};
use shopper_domain::buying::criteria::Score;
use shopper_domain::buying::dossier::{Known, Origin};
use shopper_domain::buying::value::Variable;
use shopper_domain::listing::{Listing, ListingNumber, Mark};
use shopper_domain::search::SourceState;
use shopper_domain::task::{PlanMark, TaskState};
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
                    "{}: 🔔 watching for a better one{cadence} · until {until}",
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

// a variable as a person reads it: "curtain_airbags" is "curtain airbags"
fn plain_name(variable: &Variable) -> String {
    variable.as_str().replace('_', " ")
}

// a line with the page it is from, when it is from one
fn sourced(line: &str, known: &Known) -> Block {
    match known.origin() {
        Origin::Kind { source, .. } => Block::Paragraph(vec![
            Span::Plain(format!("{line} ")),
            Span::Link {
                text: "source".to_owned(),
                url: source.url().to_owned(),
            },
        ]),
        Origin::Offer | Origin::Check { .. } | Origin::Seller { .. } | Origin::WorkedOut => {
            Block::plain(line)
        }
    }
}

// an offer as it was advised: what it asks beside what such offers ask, how it does on each thing the purchase is decided
// by and whose word that is, and what is still to be found out before paying
pub fn advised_page(
    advice: &Advice,
    offer: &Advised,
    listing: &Listing,
    photo: Option<&Photo>,
) -> Page {
    const GOOD: u32 = 67;
    const FAIR: u32 = 34;

    let offers = advice.offers();
    let is_last = offers.last().is_some_and(|last| last.listing() == offer.listing());
    let is_ask = advice.ask_first().is_some_and(|ask| ask.listing() == offer.listing());
    let is_lead = match advice.verdict() {
        Verdict::Take { lead, .. } => lead.listing() == offer.listing(),
        Verdict::NothingYet { .. } => false,
    };
    let role = match advice.verdict() {
        _ if is_ask => "Ask about it first",
        Verdict::Take { .. } if is_lead => "Take",
        Verdict::Take { .. } => "Next best",
        Verdict::NothingYet { .. } => "Nearest, not good enough yet",
    };
    let price = offer.price().map_or("no price given".to_owned(), ToString::to_string);

    let figures = [
        offer.fair_price().map(|fair| format!("such offers ask {fair}")),
        offer.loss_a_year().map(|loss| format!("loses {loss} in a year")),
        offer.cost_a_year().map(|cost| format!("costs {cost} a year in all")),
    ];
    let figures = figures.into_iter().flatten().collect::<Vec<_>>();
    let figures = (!figures.is_empty()).then(|| Block::plain(&figures.join(" · ")));
    let score = format!(
        "{}/100 for you, where {} is good enough",
        offer.score().value(),
        advice.bar().value()
    );

    let parts = offer.place().parts().iter().map(|part| {
        let mark = match part.worth().map(Score::value) {
            Some(GOOD..) => "✓",
            Some(FAIR..) => "~",
            Some(_) => "✗",
            None => "?",
        };
        let known = part.known();
        let value = known.map_or("nobody says".to_owned(), |known| known.value().to_string());
        let line = format!("{mark} {}: {value}", plain_name(part.variable()));

        known.map_or_else(|| Block::plain(&line), |known| sourced(&line, known))
    });

    let only_if = offer.only_if().iter().map(plain_name).collect::<Vec<_>>();
    let only_if = (!only_if.is_empty()).then(|| {
        let asked = only_if.join(", ");
        let hangs_on = match is_ask {
            true => format!(
                "It would be the one to take, with {}/100, if the seller can show a good answer on: {asked}",
                offer.at_best().value()
            ),
            false => format!("Only if the seller can show a good answer on: {asked}"),
        };

        Block::plain(&hangs_on)
    });

    let supports = advice.rests_on().iter().filter(|_| is_lead);
    let rests_on = supports.map(|support| {
        let line = format!(
            "It leads only while its {} is {}, against {} for {}",
            plain_name(support.variable()),
            support.known().value(),
            support.of_other().value(),
            support.other_kind()
        );

        sourced(&line, support.known())
    });

    let speaks_for = Block::plain(&format!("+ {}", offer.speaks_for()));
    let speaks_against =
        offer.speaks_against().map(|against| Block::plain(&format!("− {against}")));
    let unsaid = offer.place().unsaid().iter().map(|condition| {
        let test = condition.to_string().replace('_', " ");
        format!("the ad doesn't say: {test}")
    });
    let to_ask = unsaid.chain(offer.place().doubts().iter().cloned()).collect::<Vec<_>>();
    let to_ask = (!to_ask.is_empty())
        .then(|| Block::plain(&format!("Find out before paying: {}", to_ask.join("; "))));

    let kept_out = advice.kept_out().iter().map(|(_, count)| count).sum::<usize>();
    let mut seen = format!(
        "Chosen from {} offers, {kept_out} of them ruled out",
        advice.seen()
    );
    if !advice.unfinished().is_empty() {
        seen.push_str(&format!(
            ". Still looking then: {}",
            advice.unfinished().join(", ")
        ));
    }

    let judged_by = advice.judged_by().iter();
    let judged_by = judged_by.map(|(concern, share)| format!("{} {share}%", concern.name()));
    let judged_by = judged_by.collect::<Vec<_>>().join(", ");
    let judged_by = is_last.then(|| Block::plain(&format!("What counted: {judged_by}")));

    let left_open = (is_last && !advice.left_open().is_empty()).then(|| {
        let left_open = advice.left_open().join("; ").replace('_', " ");
        Block::plain(&format!("Not taken into account: {left_open}"))
    });

    let buttons = listing_buttons(listing);
    let watch = is_last.then(|| {
        Block::Buttons(vec![BotButton::press(
            "🔔 Watch for a better one",
            &button_data(Button::Watch),
        )])
    });

    photo
        .map(photo_block)
        .into_iter()
        .chain([Block::plain(&format!("{role}: {} · {price}", offer.name()))])
        .chain(figures)
        .chain([Block::plain(&score)])
        .chain(only_if)
        .chain(parts)
        .chain([speaks_for])
        .chain(speaks_against)
        .chain(rests_on)
        .chain(to_ask)
        .chain(judged_by)
        .chain(left_open)
        .chain(is_last.then(|| Block::plain(&seen)))
        .chain([Block::Buttons(buttons)])
        .chain(watch)
        .fold(Page::new(), Page::with_block)
}

fn listing_buttons(listing: &Listing) -> Vec<BotButton> {
    let mark = |label: &str, mark: Mark| {
        let button = Button::Mark {
            listing: listing.number(),
            mark,
        };

        BotButton::press(label, &button_data(button))
    };
    let open = listing.url().map(|url| BotButton::open("Open", url));

    open.into_iter().chain([mark("✅", Mark::Liked), mark("❌", Mark::Disliked)]).collect()
}

pub fn task_listing_page(listing: &Listing, photo: Option<&Photo>) -> Page {
    let title = format!(
        "#{} {} · {}",
        listing.number().value(),
        listing.title(),
        listing.counterparty().as_str()
    );
    photo
        .map(photo_block)
        .into_iter()
        .chain([
            Block::plain(&title),
            Block::Buttons(listing_buttons(listing)),
        ])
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
