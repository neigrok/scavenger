use std::collections::HashMap;

use shopper_actions::chat::{Button, Photo};
use shopper_domain::candidate::{Candidate, CandidateNumber, Mark};
use shopper_domain::errand::Errand;
use shopper_domain::picks::{Ending, PassedOver, Pick, Picks, Standing, Warning};
use shopper_domain::progress::{
    InquiryProgress, Look, MarketLook, MarketProgress, Phase, Progress, ResearchLook, SourceLook,
    SourceProgress, WantProgress, WatchProgress,
};
use shopper_domain::report::{Answered, Claim, Report};
use shopper_domain::research::{GuideLine, Research};
use shopper_domain::watch::Round;
use telegram_bot::messages::{Button as BotButton, Upload};
use telegram_bot::pages::{Block, Page, Span, Task};
use time::macros::offset;
use time::{OffsetDateTime, UtcOffset};

// the shopper's people live where its shops are, and the Emirates keep one time all year
pub const LOCAL_TIME: UtcOffset = offset!(+4);

// what a press carries back: which button it is, and beside a candidate its number
const STOP: &str = "stop";
const WATCH: &str = "watch";
const UNWATCH: &str = "unwatch";
const LIKED: &str = "liked";
const DISLIKED: &str = "disliked";

// how many reasons not to pick the others are told, those of the nearest misses: the rest only would tire their reader
const REASONS: usize = 8;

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
            let candidate = CandidateNumber::new(candidate.parse().ok()?);

            Some(Button::Mark { candidate, mark })
        }
    }
}

// an errand under way as a checklist that ticks off; one that is over is a line, since its answer has its own message
pub fn progress_page(progress: &Progress) -> Page {
    let title = progress.title();
    let found = progress.found();
    let unread = match progress.unread().as_slice() {
        [] => String::new(),
        titles => format!("; {} couldn't be read", titles.join(", ")),
    };

    let over = match progress.phase() {
        Phase::Researching | Phase::Searching | Phase::Choosing => None,
        Phase::Picked(0) => Some(format!(
            "{title}: I looked at {found}, and none would do{unread}"
        )),
        Phase::Picked(picked) => Some(format!(
            "{title}: I looked at {found} and picked {picked}{unread}"
        )),
        Phase::Told => Some(format!("{title}: I looked it up")),
        Phase::NothingFound => Some(format!("{title}: nothing found")),
        Phase::Unresearched => Some(format!("{title}: I couldn't find out what would do")),
        Phase::Failed => Some(format!("{title}: I couldn't finish")),
        Phase::Stopped => Some(format!("{title}: stopped")),
    };
    // once its errand is answered, a watch is all there is to tell of
    match (over, progress.watch()) {
        (Some(_), Some(watch)) => return watch_page(title, watch),
        (Some(over), None) => return Page::new().with_block(Block::plain(&over)),
        (None, _) => {}
    }

    // what to look for is found out first, when they named no thing
    let research = progress.research().map(|research| match research {
        ResearchLook::Underway => Task::new("Finding out what would do…", false),
        ResearchLook::Over => Task::new("Found out what would do", true),
    });
    // one want is followed source by source; of several, each is a line
    let mut tasks = research.into_iter().collect::<Vec<_>>();
    tasks.extend(match progress.wants() {
        [want] => source_tasks(want),
        wants => wants.iter().map(want_task).collect(),
    });
    tasks.extend(progress.inquiries().iter().map(inquiry_task));
    let is_one_market = progress.markets().len() == 1;
    tasks.extend(progress.markets().iter().map(|market| market_task(market, is_one_market)));

    let choosing = match progress.phase() {
        Phase::Choosing => format!("Choosing among {found}…"),
        Phase::Researching
        | Phase::Searching
        | Phase::Picked(_)
        | Phase::Told
        | Phase::NothingFound
        | Phase::Unresearched
        | Phase::Failed
        | Phase::Stopped => "Choosing the best few".to_owned(),
    };
    // a question has nothing to choose from
    if !progress.wants().is_empty() {
        tasks.push(Task::new(&choosing, false));
    }

    let checks = progress.checks().iter().map(|check| check.what()).collect::<Vec<_>>();
    let checks = match checks.is_empty() {
        true => None,
        false => Some(Span::Italic(format!("I'll check: {}", checks.join("; ")))),
    };

    let page = Page::new()
        .with_block(Block::Heading(title.to_owned()))
        .with_block(Block::Checklist(tasks));
    let page = match checks {
        Some(checks) => page.with_block(Block::Paragraph(vec![checks])),
        None => page,
    };
    let stop = BotButton::press("Stop", &button_data(Button::Stop));

    page.with_block(Block::Buttons(vec![stop]))
}

// a watch as a line, which an edit keeps up to date without a sound: where it looks, what it looked at, and till when
fn watch_page(title: &str, watch: &WatchProgress) -> Page {
    let since = day(watch.since());
    let looked_at = watch.looked_at();
    let news = match (watch.looking_at(), looked_at, watch.told()) {
        (Some(news), _, _) => format!("looking at {news} new…"),
        (None, 0, _) => "nothing new yet".to_owned(),
        (None, _, 0) => format!("{looked_at} new since {since}, none better"),
        (None, _, told) => format!("{looked_at} new since {since}, {told} better"),
    };

    let Some(ended_at) = watch.ended_at() else {
        let watching = match watch.places().as_slice() {
            [] => "🔔 watching".to_owned(),
            [place] => format!("🔔 watching {place}"),
            [places @ .., last] => format!("🔔 watching {} and {last}", places.join(", ")),
        };
        let until = day(watch.until());
        let stop = BotButton::press("Stop watching", &button_data(Button::Unwatch));

        return Page::new()
            .with_block(Block::plain(&format!(
                "{title}: {watching} · {news} · until {until}"
            )))
            .with_block(Block::Buttons(vec![stop]));
    };

    let ended = day(ended_at);
    let again = BotButton::press("🔔 Watch again", &button_data(Button::Watch));

    Page::new()
        .with_block(Block::plain(&format!(
            "{title}: watched until {ended} · {news}"
        )))
        .with_block(Block::Buttons(vec![again]))
}

// a day as its people's calendar has it
fn day(at: OffsetDateTime) -> String {
    let date = at.to_offset(LOCAL_TIME).date();
    let month = date.month().to_string();

    format!("{} {}", date.day(), &month[..3])
}

fn source_tasks(want: &WantProgress) -> Vec<Task> {
    let is_underway = want.look() == Some(Look::Underway);
    if want.sources().is_empty() && is_underway {
        return vec![Task::new("Asking around…", false)];
    }

    let task = |source: &SourceProgress| {
        let title = source.title();
        let found = source.found();

        match (source.look(), found) {
            (SourceLook::Underway, 0) => Task::new(&format!("{title}: looking…"), false),
            (SourceLook::Underway, _) => Task::new(&format!("{title}: {found} so far…"), false),
            (SourceLook::Over, 0) => Task::new(&format!("{title}: nothing"), true),
            (SourceLook::CutShort, 0) => Task::new(&format!("{title}: nothing in time"), true),
            (SourceLook::Failed, 0) if is_underway => {
                Task::new(&format!("{title}: can't be read, trying again…"), false)
            }
            (SourceLook::Failed, 0) => Task::new(&format!("{title}: couldn't be read"), true),
            (SourceLook::Unanswered, _) => Task::new(&format!("{title}: didn't answer"), true),
            (SourceLook::Over | SourceLook::CutShort | SourceLook::Failed, _) => {
                Task::new(&format!("{title}: {found} found"), true)
            }
        }
    };

    want.sources().iter().map(task).collect()
}

fn want_task(want: &WantProgress) -> Task {
    let name = want.name();
    let found = want.found();

    match (want.look(), found) {
        (None, _) | (Some(Look::Failed), 0) => {
            Task::new(&format!("{name}: I couldn't ask around"), true)
        }
        (Some(Look::Underway), 0) => Task::new(&format!("{name}: looking…"), false),
        (Some(Look::Underway), _) => Task::new(&format!("{name}: {found} so far…"), false),
        (Some(Look::Over | Look::CutShort), 0) => {
            Task::new(&format!("{name}: nothing found"), true)
        }
        (Some(Look::Over | Look::CutShort | Look::Failed), _) => {
            Task::new(&format!("{name}: {found} found"), true)
        }
    }
}

fn inquiry_task(inquiry: &InquiryProgress) -> Task {
    let about = inquiry.about();

    match (inquiry.look(), inquiry.said()) {
        (None, _) | (Some(Look::Failed), 0) => {
            Task::new(&format!("{about}: I couldn't read up on it"), true)
        }
        (Some(Look::Underway), _) => {
            Task::new(&format!("Reading what people say of {about}…"), false)
        }
        (Some(Look::Over), 0) => Task::new(&format!("Nobody says much of {about}"), true),
        (Some(Look::CutShort), 0) => Task::new(
            &format!("What people say of {about}: nothing in time"),
            true,
        ),
        (Some(Look::Over | Look::CutShort | Look::Failed), _) => {
            Task::new(&format!("Read what people say of {about}"), true)
        }
    }
}

// a segment's market, named by its wants when there are several
fn market_task(market: &MarketProgress, is_one: bool) -> Task {
    let of = match is_one {
        true => String::new(),
        false => format!(" of {}", market.names().join(" and ")),
    };

    match market.look() {
        MarketLook::Reading => Task::new(&format!("Reading the market{of}…"), false),
        MarketLook::Read => Task::new(&format!("Read the market{of}"), true),
        MarketLook::Untold => Task::new(&format!("No market{of} to read"), true),
    }
}

// what an errand came to: the advice and what to know before buying, then the few picked, each with what it takes to
// choose, why not the others, and what all of it rests on
pub fn ending_page(
    errand: &Errand,
    ending: &Ending,
    photos: &HashMap<CandidateNumber, Photo>,
) -> Page {
    let page = Page::new().with_block(Block::Heading(errand.goal().title().to_owned()));

    let picks = match ending {
        Ending::Picked(picks) => picks,
        Ending::Told => {
            let reports = errand.reports();
            let blocks = reports.iter().flat_map(|report| told_blocks(report, reports.len() > 1));

            return blocks.fold(page, Page::with_block);
        }
        Ending::NothingFound if errand.goal().is_question() => {
            return page
                .with_block(Block::plain("I looked, and found nothing said of it."))
                .with_block(Block::plain("Ask me another way, and I'll look again."));
        }
        Ending::NothingFound => {
            let progress = Progress::new(errand);
            let unread = progress.unread();
            let mut looked = Vec::new();
            let mut unanswered = Vec::new();
            for source in progress.wants().iter().flat_map(WantProgress::sources) {
                // two wants were looked for in the same places
                let title = source.title();
                if looked.contains(&title) || unanswered.contains(&title) || unread.contains(&title)
                {
                    continue;
                }

                match source.look() {
                    SourceLook::Unanswered => unanswered.push(title),
                    SourceLook::Underway
                    | SourceLook::Over
                    | SourceLook::CutShort
                    | SourceLook::Failed => {
                        looked.push(title);
                    }
                }
            }

            // a place that turned it down has nothing to say of it, and one that never answered is no place it looked
            let found_nothing =
                (!looked.is_empty()).then(|| format!("found nothing on {}", looked.join(", ")));
            let unreadable =
                (!unread.is_empty()).then(|| format!("couldn't read {}", unread.join(", ")));
            let done = [found_nothing, unreadable].into_iter().flatten().collect::<Vec<_>>();
            let done = match done.is_empty() {
                true => "Nobody I can ask sells this".to_owned(),
                false => format!("I {}", done.join(" and ")),
            };
            let told = match unanswered.is_empty() {
                true => format!("{done}."),
                false => format!("{done}, and {} didn't answer.", unanswered.join(", ")),
            };
            let page = page.with_block(Block::plain(&told)).with_block(Block::plain(
                "Tell me what could be different, and I'll look again.",
            ));

            return watch_block(errand).into_iter().fold(page, Page::with_block);
        }
        Ending::Unresearched => {
            return page.with_block(Block::plain(
                "I couldn't find out what would do for you, so I had nothing to look for. Ask me again, or name the \
                 thing you'd like, and I'll look for it.",
            ));
        }
        Ending::Failed => {
            return page.with_block(Block::plain(
                "Something I work with isn't answering, so I couldn't finish. Ask me again in a while.",
            ));
        }
    };

    let page = match (picks.advice(), picks.picks()) {
        ("", _) => page.with_block(Block::plain("Of all I found, nothing would do.")),
        (advice, _) => page.with_block(Block::plain(advice)),
    };
    let page = picks.warnings().iter().map(warning_block).fold(page, Page::with_block);
    let page = (1..).zip(picks.picks()).fold(page, |page, (place, pick)| {
        pick_blocks(errand, place, pick, photos).into_iter().fold(page, Page::with_block)
    });

    let guide = errand.research().and_then(Research::guide).unwrap_or_default();
    let folds = [
        guide_block(guide),
        passed_over_block(picks),
        said_block(&errand.reports()),
    ];
    let folds = folds.into_iter().flatten().collect::<Vec<_>>();
    let page = match folds.is_empty() {
        true => page,
        false => folds.into_iter().fold(page.with_block(Block::Divider), Page::with_block),
    };

    watch_block(errand).into_iter().fold(page, Page::with_block)
}

// what a round of an errand's watch found that beats what its person had: each new pick as picks are shown, at the
// place it took, with what is new to know, and the picks as they now are a press away
pub fn news_page(
    errand: &Errand,
    round: &Round,
    picks: &Picks,
    photos: &HashMap<CandidateNumber, Photo>,
) -> Page {
    let title = errand.goal().title();
    let heading = match round.newcomers(picks).len() {
        1 => format!("🔔 {title}: a new one"),
        news => format!("🔔 {title}: {news} new ones"),
    };
    let page = Page::new().with_block(Block::Heading(heading));
    let page = match picks.advice() {
        "" => page,
        advice => page.with_block(Block::plain(advice)),
    };

    let warned = round.picks_before().map_or(&[][..], Picks::warnings);
    let warnings = picks.warnings().iter();
    let warnings =
        warnings.filter(|warning| warned.iter().all(|before| before.text() != warning.text()));
    let page = warnings.map(warning_block).fold(page, Page::with_block);

    let news =
        (1..).zip(picks.picks()).filter(|(_, pick)| round.news().contains(&pick.candidate()));
    let page = news.fold(page, |page, (place, pick)| {
        pick_blocks(errand, place, pick, photos).into_iter().fold(page, Page::with_block)
    });

    let picked = (1..).zip(picks.picks()).map(|(place, pick)| {
        let price = pick.price().unwrap_or("no price given");
        Block::plain(&format!("{place}. {} · {price}", pick.name()))
    });
    let is_picked =
        |pick: &&Pick| picks.picks().iter().any(|now| now.candidate() == pick.candidate());
    let before = round.picks_before().map_or(&[][..], Picks::picks);
    let dropped = before.iter().filter(|pick| !is_picked(pick)).map(Pick::name).collect::<Vec<_>>();
    let dropped = match dropped.is_empty() {
        true => None,
        false => Some(Block::plain(&format!(
            "No longer picked: {}",
            dropped.join("; ")
        ))),
    };

    page.with_block(Block::Divider).with_block(Block::Fold {
        summary: format!("Your picks now: {}", picks.picks().len()),
        blocks: picked.chain(dropped).collect(),
    })
}

fn warning_block(warning: &Warning) -> Block {
    Block::Paragraph(vec![
        Span::Plain(format!("⚠️ {} ", warning.text())),
        source_link(warning.source()),
    ])
}

// under what an errand came to, to go on looking; there is nothing to look out for in a question
fn watch_block(errand: &Errand) -> Option<Block> {
    if errand.is_watched() || !errand.can_be_watched() {
        return None;
    }

    let watch = BotButton::press("🔔 Watch for new ones", &button_data(Button::Watch));

    Some(Block::Buttons(vec![watch]))
}

// a question answered: each thing asked in short, with who says so a press away
fn told_blocks(report: &Report, is_one_of_several: bool) -> Vec<Block> {
    let about = Block::Paragraph(vec![Span::Bold(report.about().to_owned())]);
    let about = [about].into_iter().filter(|_| is_one_of_several);

    let answers = report.answers().iter().flat_map(|answered| {
        let in_short = answered.in_short().unwrap_or("I found nothing on this.");
        let question = Block::Paragraph(vec![Span::Bold(answered.question().to_owned())]);
        let claims = answered.claims();
        let sources = match claims.is_empty() {
            true => None,
            false => Some(Block::Fold {
                summary: format!("Who says so: {}", claims.len()),
                blocks: claims.iter().map(claim_block).collect(),
            }),
        };

        [question, Block::plain(in_short)].into_iter().chain(sources)
    });

    about.chain(answers).collect()
}

// why research chose what was looked for, each line with who says so
fn guide_block(guide: &[GuideLine]) -> Option<Block> {
    if guide.is_empty() {
        return None;
    }

    let line = |line: &GuideLine| {
        let mut spans = vec![Span::Plain(format!("• {}", line.says()))];
        for (place, claim) in line.sources().iter().enumerate() {
            let between = match place {
                0 => " ",
                _ => ", ",
            };
            spans.push(Span::Plain(between.to_owned()));
            spans.push(source_link(claim));
        }

        Block::Paragraph(spans)
    };

    Some(Block::Fold {
        summary: "Why I looked for these".to_owned(),
        blocks: guide.iter().map(line).collect(),
    })
}

// all that was said of such things, for whoever wants to see what the picks rest on
fn said_block(reports: &[&Report]) -> Option<Block> {
    let count = reports.iter().map(|report| report.claims().count()).sum::<usize>();
    if count == 0 {
        return None;
    }

    let answered = |answered: &Answered| {
        let question = Block::Paragraph(vec![Span::Bold(answered.question().to_owned())]);
        [question].into_iter().chain(answered.claims().iter().map(claim_block)).collect::<Vec<_>>()
    };
    let answers = reports.iter().flat_map(|report| report.answers());
    let answers = answers.filter(|answered| !answered.claims().is_empty());

    Some(Block::Fold {
        summary: format!("What owners and tests say: {count}"),
        blocks: answers.flat_map(answered).collect(),
    })
}

fn claim_block(claim: &Claim) -> Block {
    Block::Paragraph(vec![
        Span::Plain(format!("• {} ", claim.says())),
        source_link(claim),
    ])
}

fn source_link(claim: &Claim) -> Span {
    let text = match claim.when() {
        Some(when) => format!("{}, {when}", claim.who()),
        None => claim.who().to_owned(),
    };

    Span::Link {
        text,
        url: claim.url().to_owned(),
    }
}

fn pick_blocks(
    errand: &Errand,
    place: usize,
    pick: &Pick,
    photos: &HashMap<CandidateNumber, Photo>,
) -> Vec<Block> {
    let number = pick.candidate();
    let candidate = errand.candidate(number);

    let name = Span::Bold(format!("{place}. {}", pick.name()));
    let price = match (pick.price(), pick.market()) {
        (Some(price), Some(market)) => format!("{price} ({market})"),
        (Some(price), None) => price.to_owned(),
        (None, _) => "no price given".to_owned(),
    };
    let speaks_against = pick.speaks_against().map(|against| Block::plain(&format!("− {against}")));

    let shown = pick.checks().iter().filter_map(|checked| match checked.standing() {
        Standing::Shown(claim) => Some(Block::Paragraph(vec![
            Span::Italic(format!("Shown: {} ", checked.what())),
            source_link(claim),
        ])),
        Standing::Claimed | Standing::Unknown => None,
    });
    let checked = |standing: &Standing| {
        let checks = pick.checks().iter().filter(|checked| checked.standing() == standing);
        checks.map(|checked| checked.what()).collect::<Vec<_>>().join("; ")
    };
    let checks = [
        ("The seller says", checked(&Standing::Claimed)),
        ("Not said", checked(&Standing::Unknown)),
    ]
    .into_iter()
    .filter(|(_, what)| !what.is_empty())
    .map(|(said, what)| Block::Paragraph(vec![Span::Italic(format!("{said}: {what}"))]));

    [Block::Divider]
        .into_iter()
        .chain(photos.get(&number).map(photo_block))
        .chain([
            Block::Paragraph(vec![name, Span::Plain(format!(" · {price}"))]),
            Block::plain(&format!("+ {}", pick.speaks_for())),
        ])
        .chain(speaks_against)
        .chain(shown)
        .chain(checks)
        .chain(candidate.map(candidate_buttons))
        .collect()
}

fn passed_over_block(picks: &Picks) -> Option<Block> {
    let count = picks.passed_over().iter().map(|passed| passed.candidates().len()).sum::<usize>();
    if count == 0 {
        return None;
    }

    let line = |passed: &PassedOver| {
        Block::plain(&format!("{}: {}", passed.why(), passed.candidates().len()))
    };
    let (nearest, others) = picks.passed_over().split_at(picks.passed_over().len().min(REASONS));
    let others = others.iter().map(|passed| passed.candidates().len()).sum::<usize>();
    let others = match others {
        0 => None,
        others => Some(Block::plain(&format!("Further off: {others}"))),
    };
    let summary = match picks.picks().is_empty() {
        true => format!("Why none of the {count}"),
        false => format!("Why not the other {count}"),
    };

    Some(Block::Fold {
        summary,
        blocks: nearest.iter().map(line).chain(others).collect(),
    })
}

// things on offer by their sellers' titles, with nothing said of them
pub fn candidates_page(
    candidates: &[&Candidate],
    photos: &HashMap<CandidateNumber, Photo>,
) -> Page {
    let blocks = candidates.iter().flat_map(|candidate| {
        let title = Span::Bold(candidate.find().title().to_owned());
        let photo = photos.get(&candidate.number()).map(photo_block);

        photo
            .into_iter()
            .chain([Block::Paragraph(vec![title]), candidate_buttons(candidate)])
            .collect::<Vec<_>>()
    });

    blocks.fold(Page::new(), Page::with_block)
}

fn photo_block(photo: &Photo) -> Block {
    Block::Photo(Upload::new(
        photo.name(),
        photo.media_type(),
        photo.bytes().to_vec(),
    ))
}

fn candidate_buttons(candidate: &Candidate) -> Block {
    let open = candidate.find().url().map(|url| BotButton::open("Open", url));
    let press = |text: &str, mark: Mark| {
        let candidate = candidate.number();
        BotButton::press(text, &button_data(Button::Mark { candidate, mark }))
    };
    let presses = [press("✅", Mark::Liked), press("❌", Mark::Disliked)];

    Block::Buttons(open.into_iter().chain(presses).collect())
}

#[cfg(test)]
mod tests {
    use shopper_actions::testing::errand;
    use shopper_domain::candidate::{Find, FindingPlace, ItemId};
    use shopper_domain::errand::Stage;
    use shopper_domain::fact::Fact;
    use shopper_domain::goal::{
        Check, Goal, GoalChange, NewInquiry, NewWant, Terms, WantChange, WantNumber, Weight,
    };
    use shopper_domain::market::Segment;
    use shopper_domain::picks::{Checked, Fit, Glance};
    use shopper_domain::research::Conclusion;
    use shopper_domain::search::{CounterpartyId, OrderId};
    use shopper_domain::step::Work;
    use telegram_bot::messages::Action;
    use time::Duration;

    use super::*;

    // a page as its reader sees it, a line for each block
    fn lines(blocks: &[Block]) -> Vec<String> {
        let button = |button: &BotButton| match button.action() {
            Action::Open { url } => format!("[{} {url}]", button.text()),
            Action::Press { data } => format!("[{} {data}]", button.text()),
        };
        let span = |span: &Span| match span {
            Span::Plain(text) => text.clone(),
            Span::Bold(text) => format!("*{text}*"),
            Span::Italic(text) => format!("_{text}_"),
            Span::Link { text, url } => format!("[{text} {url}]"),
        };
        let task = |task: &Task| {
            let tick = if task.is_done() { "x" } else { " " };
            format!("[{tick}] {}", task.text())
        };

        blocks
            .iter()
            .flat_map(|block| match block {
                Block::Heading(text) => vec![format!("# {text}")],
                Block::Paragraph(spans) => vec![spans.iter().map(span).collect()],
                Block::Footer(text) => vec![format!("({text})")],
                Block::Checklist(tasks) => tasks.iter().map(task).collect(),
                Block::Photo(_) => vec!["a photo".to_owned()],
                Block::Buttons(buttons) => {
                    vec![buttons.iter().map(button).collect::<Vec<_>>().join(" ")]
                }
                Block::Fold { summary, blocks } => {
                    let folded = lines(blocks).into_iter().map(|line| format!("> {line}"));
                    [format!("> {summary}")].into_iter().chain(folded).collect()
                }
                Block::Divider => vec!["---".to_owned()],
            })
            .collect()
    }

    fn found(order: OrderId, counterparty: &str, slot: u64, url: Option<&str>) -> Fact {
        let counterparty = CounterpartyId::new(counterparty);
        let place = FindingPlace::new(order, slot);
        let item = ItemId::found(&counterparty, None, place);

        Fact::Found(Find::new(
            item,
            counterparty,
            place,
            &format!("Sofa {slot}"),
            url,
        ))
    }

    fn told(errand: Errand, facts: &[Fact]) -> Errand {
        let now = errand.started_at();

        facts.iter().fold(errand, |errand, fact| errand.told(fact, now).into_parts().0)
    }

    fn sofa_errand(wants: &[&str]) -> Errand {
        let (errand, _) = errand(100, 1, wants).started().into_parts();
        let now = errand.started_at();
        let checks = GoalChange {
            checks: Some(vec![
                Check::new("fits a wall of 2 m", Weight::Must),
                Check::new("washable cover", Weight::Nice),
            ]),
            ..GoalChange::default()
        };

        errand.changed(&checks, now).unwrap().into_parts().0
    }

    fn counterparties(titles: &[&str]) -> Vec<(CounterpartyId, String)> {
        let counterparty = |title: &&str| (CounterpartyId::new(title), title.to_string());

        titles.iter().map(counterparty).collect()
    }

    #[test]
    fn an_errand_ticks_off_source_by_source_and_shrinks_to_a_line_once_it_is_over() {
        let asking = sofa_errand(&["sofa"]);
        let order = asking.searches()[0].order();
        let looking = told(
            asking.clone(),
            &[
                Fact::Asked {
                    order,
                    counterparties: counterparties(&[
                        "Big shop",
                        "Small shop",
                        "Car shop",
                        "Old shop",
                        "Shut shop",
                    ]),
                },
                Fact::SourceRefused {
                    order,
                    counterparty: CounterpartyId::new("Car shop"),
                    reason: "I only know cars".to_owned(),
                },
                found(order, "Big shop", 1, None),
                found(order, "Small shop", 2, None),
                Fact::SourceDone {
                    order,
                    counterparty: CounterpartyId::new("Small shop"),
                },
                failing(order, "Shut shop"),
            ],
        );
        let choosing = told(looking.clone(), &[Fact::OrderEnded(order)]);
        let picked = told(
            choosing.clone(),
            &[
                Fact::Compared {
                    revision: choosing.goal().revision(),
                    round: 0,
                    picks: Picks::new("", Vec::new(), Vec::new()),
                },
                Fact::Failed(Work::Answer {
                    revision: choosing.goal().revision(),
                    round: 0,
                }),
            ],
        );
        let stopped = told(looking.clone(), &[Fact::Stopped]);

        let [asking, looking, choosing, picked, stopped] =
            [asking, looking, choosing, picked, stopped]
                .map(|errand| lines(progress_page(&Progress::new(&errand)).blocks()));
        assert_eq!(
            asking,
            [
                "# sofa",
                "[ ] Asking around…",
                "[ ] Choosing the best few",
                "_I'll check: fits a wall of 2 m; washable cover_",
                "[Stop stop]",
            ]
        );
        assert_eq!(
            looking[1..6],
            [
                "[ ] Big shop: 1 so far…",
                "[x] Small shop: 1 found",
                "[ ] Old shop: looking…",
                "[ ] Shut shop: can't be read, trying again…",
                "[ ] Choosing the best few",
            ]
        );
        assert_eq!(
            choosing[1..6],
            [
                "[x] Big shop: 1 found",
                "[x] Small shop: 1 found",
                "[x] Old shop: didn't answer",
                "[x] Shut shop: couldn't be read",
                "[ ] Choosing among 2…",
            ]
        );
        assert_eq!(
            picked,
            ["sofa: I looked at 2, and none would do; Shut shop couldn't be read"]
        );
        assert_eq!(stopped, ["sofa: stopped"]);
    }

    fn failing(order: OrderId, counterparty: &str) -> Fact {
        Fact::SourceFailing {
            order,
            counterparty: CounterpartyId::new(counterparty),
            reason: "Turned away".to_owned(),
        }
    }

    fn questions() -> Vec<String> {
        vec!["What breaks?".to_owned(), "Is it washable?".to_owned()]
    }

    fn legs() -> Claim {
        Claim::new(
            "The legs come off.",
            "A test",
            Some("Jan 2026"),
            "https://example.com/tests/1",
        )
    }

    // what is said of a sofa: much of its legs, nothing of its cover
    fn report() -> Report {
        Report::new(
            "Grey sofa",
            vec![
                Answered::new("What breaks?", Some("The legs."), vec![legs()]),
                Answered::new("Is it washable?", None, Vec::new()),
            ],
        )
    }

    #[test]
    fn a_question_is_answered_in_short_with_who_says_so_folded_under_it() {
        let sofa = sofa_errand(&["sofa"]);
        let inquiry = NewInquiry::new("Grey sofa", &questions());
        let goal = Goal::new("Does it last?", "", &[], &[inquiry], Vec::new(), "").unwrap();
        let errand = Errand::new(sofa.id(), sofa.person(), goal, sofa.started_at());

        let (asking, _) = errand.started().into_parts();
        let order = asking.searches()[0].order();
        let told = told(
            asking.clone(),
            &[
                Fact::Asked {
                    order,
                    counterparties: counterparties(&["Library"]),
                },
                Fact::Reported {
                    order,
                    report: report(),
                },
            ],
        );

        let answer = ending_page(&told, &Ending::Told, &HashMap::new());
        let nothing = ending_page(&asking, &Ending::NothingFound, &HashMap::new());

        assert_eq!(
            lines(progress_page(&Progress::new(&asking)).blocks()),
            [
                "# Does it last?",
                "[ ] Reading what people say of Grey sofa…",
                "[Stop stop]",
            ]
        );
        assert_eq!(
            lines(answer.blocks()),
            [
                "# Does it last?",
                "*What breaks?*",
                "The legs.",
                "> Who says so: 1",
                "> • The legs come off. [A test, Jan 2026 https://example.com/tests/1]",
                "*Is it washable?*",
                "I found nothing on this.",
            ]
        );
        assert_eq!(
            lines(nothing.blocks()),
            [
                "# Does it last?",
                "I looked, and found nothing said of it.",
                "Ask me another way, and I'll look again.",
            ]
        );
    }

    #[test]
    fn picks_come_with_what_to_know_before_buying_and_whose_word_it_is() {
        let errand = sofa_errand(&["sofa"]);
        let now = errand.started_at();
        let inquired = GoalChange {
            inquiries_added: vec![NewInquiry::new("Grey sofa", &questions())],
            ..GoalChange::default()
        };
        let (errand, _) = errand.changed(&inquired, now).unwrap().into_parts();
        let errand = told(
            errand.clone(),
            &[
                found(errand.searches()[0].order(), "Big shop", 1, None),
                Fact::Reported {
                    order: errand.searches()[1].order(),
                    report: report(),
                },
            ],
        );

        let sturdy = Checked::new("sturdy", Standing::Shown(legs()));
        let pick =
            Pick::new(CandidateNumber::new(1), "Grey sofa", "It fits").with_checks(vec![sturdy]);
        let picks = Picks::new("Take it.", vec![pick], Vec::new())
            .with_warnings(vec![Warning::new("Look at the legs.", legs())]);

        let page = ending_page(&errand, &Ending::Picked(picks), &HashMap::new());

        assert_eq!(
            lines(page.blocks()),
            [
                "# sofa",
                "Take it.",
                "⚠️ Look at the legs. [A test, Jan 2026 https://example.com/tests/1]",
                "---",
                "*1. Grey sofa* · no price given",
                "+ It fits",
                "_Shown: sturdy _[A test, Jan 2026 https://example.com/tests/1]",
                "[✅ liked/1] [❌ disliked/1]",
                "---",
                "> What owners and tests say: 1",
                "> *What breaks?*",
                "> • The legs come off. [A test, Jan 2026 https://example.com/tests/1]",
                "[🔔 Watch for new ones watch]",
            ]
        );
    }

    #[test]
    fn an_errand_that_named_no_thing_first_finds_out_what_would_do_and_its_picks_say_why_these() {
        let sofa = sofa_errand(&["sofa"]);
        let goal = Goal::new(
            "A sofa that lasts",
            "A sofa for a family with a big dog",
            &[],
            &[],
            Vec::new(),
            "",
        )
        .unwrap();
        let errand = Errand::new(sofa.id(), sofa.person(), goal, sofa.started_at());
        let (researching, _) = errand.started().into_parts();

        let leather = NewWant::new("Leather sofa", Terms::new(r#"{"want":"leather sofa"}"#));
        let conclusion = Conclusion::new(
            vec![
                GuideLine::new("Leather takes claws best", vec![legs()]),
                GuideLine::new("Most cost 2,000 AED on Big shop", Vec::new()),
            ],
            vec![leather],
            Vec::new(),
            "",
        );
        let searching = told(
            researching.clone(),
            &[Fact::Researched {
                order: researching.id().research_order(),
                conclusion,
            }],
        );
        let pick = Pick::new(CandidateNumber::new(1), "Leather sofa", "It fits");
        let picks = Picks::new("Take it.", vec![pick], Vec::new());
        let order = searching.searches().last().unwrap().order();
        let answered = told(searching.clone(), &[found(order, "Big shop", 1, None)]);

        let [researching, searching] = [researching, searching]
            .map(|errand| lines(progress_page(&Progress::new(&errand)).blocks()));
        let answer = ending_page(&answered, &Ending::Picked(picks), &HashMap::new());

        assert_eq!(
            researching,
            [
                "# A sofa that lasts",
                "[ ] Finding out what would do…",
                "[Stop stop]",
            ]
        );
        assert_eq!(
            searching[1..3],
            ["[x] Found out what would do", "[ ] Asking around…"]
        );
        assert_eq!(
            lines(answer.blocks()),
            [
                "# A sofa that lasts",
                "Take it.",
                "---",
                "*1. Leather sofa* · no price given",
                "+ It fits",
                "[✅ liked/1] [❌ disliked/1]",
                "---",
                "> Why I looked for these",
                "> • Leather takes claws best [A test, Jan 2026 https://example.com/tests/1]",
                "> • Most cost 2,000 AED on Big shop",
                "[🔔 Watch for new ones watch]",
            ]
        );
    }

    #[test]
    fn several_wants_are_a_line_each_and_so_is_each_market_they_name() {
        let errand = sofa_errand(&["grey sofa", "blue sofa", "red sofa"]);
        let [grey, blue] = [0, 1].map(|want: usize| errand.searches()[want].order());
        let sofas = Segment::new(r#"{"want":"sofa"}"#);
        let red_sofas = Segment::new(r#"{"want":"red sofa"}"#);
        let segment = |number: u32, segment: &Segment| WantChange {
            number: WantNumber::new(number),
            name: None,
            terms: None,
            segment: Some(segment.clone()),
        };
        let priced = GoalChange {
            changed: vec![
                segment(1, &sofas),
                segment(2, &sofas),
                segment(3, &red_sofas),
            ],
            ..GoalChange::default()
        };

        let now = errand.started_at();
        let (errand, _) = errand.changed(&priced, now).unwrap().into_parts();
        let errand = told(
            errand.clone(),
            &[
                Fact::Asked {
                    order: grey,
                    counterparties: counterparties(&["Big shop"]),
                },
                found(grey, "Big shop", 1, None),
                found(grey, "Big shop", 2, None),
                Fact::OrderEnded(blue),
                Fact::MarketKnown(errand.id().market_order(red_sofas.id())),
            ],
        );

        let lines = lines(progress_page(&Progress::new(&errand)).blocks());

        assert_eq!(
            lines[1..6],
            [
                "[ ] grey sofa: 2 so far…",
                "[x] blue sofa: nothing found",
                "[ ] red sofa: looking…",
                "[ ] Reading the market of grey sofa and blue sofa…",
                "[x] Read the market of red sofa",
            ]
        );
    }

    #[test]
    fn picks_are_shown_best_first_with_what_speaks_for_and_against_and_why_not_the_others() {
        let errand = sofa_errand(&["sofa"]);
        let order = errand.searches()[0].order();
        let errand = told(
            errand,
            &[
                found(order, "Big shop", 1, None),
                found(order, "Big shop", 2, Some("https://shop.test/2")),
                found(order, "Big shop", 3, None),
                found(order, "Big shop", 4, None),
            ],
        );

        let number = CandidateNumber::new;
        let first = Pick::new(number(2), "Grey, three seats", "The only one under 2 m")
            .with_price(Some("900 AED"))
            .with_market(Some("300 AED under like ones"))
            .with_speaks_against(Some("No photo of the back"))
            .with_checks(vec![
                Checked::new("fits a wall of 2 m", Standing::Claimed),
                Checked::new("washable cover", Standing::Unknown),
            ]);
        let second = Pick::new(number(1), "Blue, two seats", "It can be had today");
        let others = vec![PassedOver::new("Too wide", vec![number(3), number(4)])];
        let picks = Picks::new("I'd take the first.", vec![first, second], others);
        let photo = Photo::new("1.jpg", "image/jpeg", b"a photo".to_vec());
        let photos = HashMap::from([(number(2), photo)]);

        let picked = ending_page(&errand, &Ending::Picked(picks), &photos);
        let many = (3..=12)
            .map(|other| PassedOver::new(&format!("Costs {other},000 AED"), vec![number(other)]));
        let none = Ending::Picked(Picks::new("", Vec::new(), many.collect()));
        let none = ending_page(&errand, &none, &photos);

        assert_eq!(
            lines(picked.blocks()),
            [
                "# sofa",
                "I'd take the first.",
                "---",
                "a photo",
                "*1. Grey, three seats* · 900 AED (300 AED under like ones)",
                "+ The only one under 2 m",
                "− No photo of the back",
                "_The seller says: fits a wall of 2 m_",
                "_Not said: washable cover_",
                "[Open https://shop.test/2] [✅ liked/2] [❌ disliked/2]",
                "---",
                "*2. Blue, two seats* · no price given",
                "+ It can be had today",
                "[✅ liked/1] [❌ disliked/1]",
                "---",
                "> Why not the other 2",
                "> Too wide: 2",
                "[🔔 Watch for new ones watch]",
            ]
        );
        assert_eq!(
            lines(none.blocks()),
            [
                "# sofa",
                "Of all I found, nothing would do.",
                "---",
                "> Why none of the 10",
                "> Costs 3,000 AED: 1",
                "> Costs 4,000 AED: 1",
                "> Costs 5,000 AED: 1",
                "> Costs 6,000 AED: 1",
                "> Costs 7,000 AED: 1",
                "> Costs 8,000 AED: 1",
                "> Costs 9,000 AED: 1",
                "> Costs 10,000 AED: 1",
                "> Further off: 2",
                "[🔔 Watch for new ones watch]",
            ]
        );
    }

    #[test]
    fn a_watched_errand_is_a_line_of_what_it_looked_at_and_its_news_shows_what_it_beats() {
        let errand = sofa_errand(&["sofa"]);
        let order = errand.searches()[0].order();
        let watching = errand.id().watch_order(&errand.goal().wants()[0], 1);
        let revision = errand.goal().revision();
        let started_at = errand.started_at();
        let tell = |errand: Errand, facts: Vec<(i64, Fact)>| {
            facts.into_iter().fold(errand, |errand, (seconds, fact)| {
                errand.told(&fact, started_at + Duration::seconds(seconds)).into_parts().0
            })
        };
        let number = CandidateNumber::new;
        let grey = Pick::new(number(1), "Grey sofa", "It fits").with_price(Some("900 AED"));
        let blue =
            Pick::new(number(2), "Blue sofa", "It fits for less").with_price(Some("800 AED"));
        let day = 86_400;

        let answered = tell(
            errand,
            vec![
                (
                    1,
                    Fact::Asked {
                        order,
                        counterparties: counterparties(&["Big shop"]),
                    },
                ),
                (2, found(order, "Big shop", 1, None)),
                (3, Fact::OrderEnded(order)),
                (
                    4,
                    Fact::Compared {
                        revision,
                        round: 0,
                        picks: Picks::new("Take it.", vec![grey.clone()], Vec::new()),
                    },
                ),
                (5, Fact::Failed(Work::Answer { revision, round: 0 })),
            ],
        );
        let watched = tell(
            answered,
            vec![
                (
                    3600,
                    Fact::Watched {
                        until: started_at + Duration::days(30),
                    },
                ),
                (
                    3601,
                    Fact::Asked {
                        order: watching,
                        counterparties: counterparties(&["Big shop", "Small shop", "Old shop"]),
                    },
                ),
            ],
        );
        let looking = tell(
            watched.clone(),
            vec![
                (2 * day, found(watching, "Small shop", 2, None)),
                (2 * day + 300, Fact::TimePassed),
            ],
        );
        let answering = tell(
            looking.clone(),
            vec![
                (
                    2 * day + 310,
                    Fact::Sifted {
                        revision,
                        round: 1,
                        glances: vec![
                            Glance::new(number(1), Fit::new(7), ""),
                            Glance::new(number(2), Fit::new(8), ""),
                        ],
                    },
                ),
                (
                    2 * day + 320,
                    Fact::Compared {
                        revision,
                        round: 1,
                        picks: Picks::new(
                            "The blue one is the same for 100 AED less.",
                            vec![blue],
                            Vec::new(),
                        ),
                    },
                ),
            ],
        );
        let told = tell(
            answering.clone(),
            vec![(
                2 * day + 330,
                Fact::Failed(Work::Answer { revision, round: 1 }),
            )],
        );
        let unwatched = tell(told.clone(), vec![(3 * day, Fact::Unwatched)]);

        let Stage::Answering(round, Ending::Picked(picks)) = answering.stage() else {
            panic!("the round has nothing to tell");
        };
        let news = news_page(&answering, round, picks, &HashMap::new());
        let [watched, looking, told, unwatched] = [watched, looking, told, unwatched]
            .map(|errand| lines(progress_page(&Progress::new(&errand)).blocks()));

        assert_eq!(
            watched,
            [
                "sofa: 🔔 watching Big shop, Small shop and Old shop · nothing new yet · until 31 Jan",
                "[Stop watching unwatch]",
            ]
        );
        assert_eq!(
            looking[0],
            "sofa: 🔔 watching Big shop, Small shop and Old shop · looking at 1 new… · until 31 Jan"
        );
        assert_eq!(
            lines(news.blocks()),
            [
                "# 🔔 sofa: a new one",
                "The blue one is the same for 100 AED less.",
                "---",
                "*1. Blue sofa* · 800 AED",
                "+ It fits for less",
                "[✅ liked/2] [❌ disliked/2]",
                "---",
                "> Your picks now: 1",
                "> 1. Blue sofa · 800 AED",
                "> No longer picked: Grey sofa",
            ]
        );
        assert_eq!(
            told[0],
            "sofa: 🔔 watching Big shop, Small shop and Old shop · 1 new since 1 Jan, 1 better · until 31 Jan"
        );
        assert_eq!(
            unwatched,
            [
                "sofa: watched until 4 Jan · 1 new since 1 Jan, 1 better",
                "[🔔 Watch again watch]"
            ]
        );
    }

    #[test]
    fn an_errand_that_found_nothing_tells_where_it_looked_and_who_never_answered() {
        let errand = sofa_errand(&["grey sofa", "blue sofa"]);
        let orders = [0, 1].map(|want: usize| errand.searches()[want].order());
        let facts = orders.map(|order| Fact::Asked {
            order,
            counterparties: counterparties(&["Big shop", "Car shop", "Shut shop", "Silent shop"]),
        });
        let errand = told(errand, &facts);

        let answers = orders.map(|order| {
            [
                Fact::SourceDone {
                    order,
                    counterparty: CounterpartyId::new("Big shop"),
                },
                Fact::SourceRefused {
                    order,
                    counterparty: CounterpartyId::new("Car shop"),
                    reason: "I only know cars".to_owned(),
                },
                failing(order, "Shut shop"),
                Fact::OrderEnded(order),
            ]
        });
        let errand = told(errand, answers.as_flattened());

        let nothing = ending_page(&errand, &Ending::NothingFound, &HashMap::new());

        assert_eq!(
            lines(nothing.blocks()),
            [
                "# grey sofa or blue sofa",
                "I found nothing on Big shop and couldn't read Shut shop, and Silent shop didn't answer.",
                "Tell me what could be different, and I'll look again.",
                "[🔔 Watch for new ones watch]",
            ]
        );
    }

    #[test]
    fn a_press_tells_the_button_it_was_drawn_as() {
        let twelfth = CandidateNumber::new(12);
        let buttons = [
            Button::Stop,
            Button::Mark {
                candidate: twelfth,
                mark: Mark::Liked,
            },
            Button::Mark {
                candidate: twelfth,
                mark: Mark::Disliked,
            },
        ];

        let pressed = buttons.map(|button| pressed_button(&button_data(button)));
        let old = ["liked", "liked/", "loved/1", ""].map(pressed_button);

        assert_eq!(pressed, buttons.map(Some));
        assert_eq!(old, [None; 4]);
    }
}
