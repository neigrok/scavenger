use std::collections::HashMap;

use shopper_actions::chat::{Button, Photo, TaskLive};
use shopper_domain::candidate::{Candidate, CandidateNumber, Mark};
use shopper_domain::errand::Errand;
use shopper_domain::needs::Meets;
use shopper_domain::picks::{Ending, Pick, Picks, Warning};
use shopper_domain::progress::{
    InquiryProgress, Look, MarketLook, MarketProgress, Phase, Progress, ResearchLook, SourceLook,
    SourceProgress, WantProgress, WatchProgress,
};
use shopper_domain::report::{Claim, Report};
use shopper_domain::research::{GuideLine, Research};
use shopper_domain::search::SourceState;
use shopper_domain::task::{PlanMark, TaskState};
use shopper_domain::task_search::{Sought, TaskSearch};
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

// how many reasons not to pick the others are told, those of the nearest misses
const REASONS: usize = 5;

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

    // what each thing found is judged by, so they can say at once what is wrong with it
    let needs = progress.needs().iter().map(|need| match need.why() {
        "" => Block::plain(&format!("• {}", need.what())),
        why => Block::plain(&format!("• {}, as {why}", need.what())),
    });
    let needs = match progress.needs().is_empty() {
        true => Vec::new(),
        false => [Block::plain("What you need of it:")].into_iter().chain(needs).collect(),
    };
    let stop = BotButton::press("Stop", &button_data(Button::Stop));

    let page = Page::new()
        .with_block(Block::Heading(title.to_owned()))
        .with_block(Block::Checklist(tasks));
    let page = needs.into_iter().fold(page, Page::with_block);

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

// what an errand came to, in plain words: the advice and what to know before buying, why these were looked for and why
// not the others. Each pick follows in a message of its own
pub fn ending_page(errand: &Errand, ending: &Ending) -> Page {
    let page = Page::new().with_block(Block::plain(errand.goal().title()));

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

    let page = match picks.advice() {
        "" => page.with_block(Block::plain("Of all I found, nothing would do.")),
        advice => page.with_block(Block::plain(advice)),
    };
    let page = picks.warnings().iter().map(warning_block).fold(page, Page::with_block);

    let guide = errand.research().and_then(Research::guide).unwrap_or_default();
    let page = guide_blocks(guide).into_iter().fold(page, Page::with_block);
    let page = passed_over_blocks(picks).into_iter().fold(page, Page::with_block);

    watch_block(errand).into_iter().fold(page, Page::with_block)
}

// one pick as a message of its own: its photo, what it is and costs, how well it meets their needs out of 100 and why,
// need by need with whose word it is, what speaks for and against it, and the buttons to open and mark it
pub fn pick_page(errand: &Errand, place: usize, pick: &Pick, photo: Option<&Photo>) -> Page {
    let price = match (pick.price(), pick.market()) {
        (Some(price), Some(market)) => format!("{price} ({market})"),
        (Some(price), None) => price.to_owned(),
        (None, _) => "no price given".to_owned(),
    };
    let named = Block::plain(&format!("{place}. {} · {price}", pick.name()));
    let score =
        pick.score().map(|score| Block::plain(&format!("Meets your needs: {}/100", score.value())));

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
    let speaks_against = pick.speaks_against().map(|against| Block::plain(&format!("− {against}")));
    let candidate = errand.candidate(pick.candidate());

    photo
        .map(photo_block)
        .into_iter()
        .chain([named])
        .chain(score)
        .chain(judged)
        .chain([speaks_for])
        .chain(speaks_against)
        .chain(candidate.map(candidate_buttons))
        .fold(Page::new(), Page::with_block)
}

// what a round of an errand's watch found that beats what its person had, in plain words: what is new to know, and the
// picks as they now are. Each new pick follows in a message of its own
pub fn news_page(errand: &Errand, round: &Round, picks: &Picks) -> Page {
    let title = errand.goal().title();
    let heading = match round.newcomers(picks).len() {
        1 => format!("🔔 {title}: a new one"),
        news => format!("🔔 {title}: {news} new ones"),
    };
    let page = Page::new().with_block(Block::plain(&heading));
    let page = match picks.advice() {
        "" => page,
        advice => page.with_block(Block::plain(advice)),
    };

    let warned = round.picks_before().map_or(&[][..], Picks::warnings);
    let warnings = picks.warnings().iter();
    let warnings =
        warnings.filter(|warning| warned.iter().all(|before| before.text() != warning.text()));
    let page = warnings.map(warning_block).fold(page, Page::with_block);

    let picked = (1..).zip(picks.picks()).map(|(place, pick)| {
        let price = pick.price().unwrap_or("no price given");
        let score = pick.score().map(|score| format!(" · {}/100", score.value()));
        Block::plain(&format!(
            "{place}. {} · {price}{}",
            pick.name(),
            score.unwrap_or_default()
        ))
    });
    let picked = [Block::plain("Your picks now:")].into_iter().chain(picked);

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

    picked.chain(dropped).fold(page, Page::with_block)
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

// a question answered: each thing asked in short, with who says so
fn told_blocks(report: &Report, is_one_of_several: bool) -> Vec<Block> {
    let about = Block::plain(report.about());
    let about = [about].into_iter().filter(|_| is_one_of_several);

    let answers = report.answers().iter().flat_map(|answered| {
        let in_short = answered.in_short().unwrap_or("I found nothing on this.");
        let told = [Block::plain(answered.question()), Block::plain(in_short)];

        told.into_iter().chain(sources_block("Who says so:", answered.claims()))
    });

    about.chain(answers).collect()
}

// why research chose what was looked for, each line with who says so
fn guide_blocks(guide: &[GuideLine]) -> Vec<Block> {
    if guide.is_empty() {
        return Vec::new();
    }

    let lines = guide.iter().map(|line| {
        let says = Span::Plain(format!("• {}", line.says()));
        let sources = line
            .sources()
            .iter()
            .flat_map(|claim| [Span::Plain(" ".to_owned()), source_link(claim)]);

        Block::Paragraph([says].into_iter().chain(sources).collect())
    });

    [Block::plain("Why I looked for these:")].into_iter().chain(lines).collect()
}

// a line of who says so, each a link to where they say it
fn sources_block(lead: &str, claims: &[Claim]) -> Option<Block> {
    if claims.is_empty() {
        return None;
    }

    let mut spans = vec![Span::Plain(lead.to_owned())];
    for claim in claims {
        spans.push(Span::Plain(" ".to_owned()));
        spans.push(source_link(claim));
    }

    Some(Block::Paragraph(spans))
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

// why not the others, the nearest misses first: the rest only would tire their reader
fn passed_over_blocks(picks: &Picks) -> Vec<Block> {
    let count = picks.passed_over().iter().map(|passed| passed.candidates().len()).sum::<usize>();
    if count == 0 {
        return Vec::new();
    }

    let (nearest, others) = picks.passed_over().split_at(picks.passed_over().len().min(REASONS));
    let nearest = nearest.iter().map(|passed| {
        Block::plain(&format!(
            "• {}: {}",
            passed.why(),
            passed.candidates().len()
        ))
    });
    let others = others.iter().map(|passed| passed.candidates().len()).sum::<usize>();
    let others = match others {
        0 => None,
        others => Some(Block::plain(&format!("• further off: {others}"))),
    };
    let lead = match picks.picks().is_empty() {
        true => Block::plain(&format!("Why none of the {count}:")),
        false => Block::plain(&format!("Why not the other {count}:")),
    };

    [lead].into_iter().chain(nearest).chain(others).collect()
}

// things on offer by their sellers' titles, with nothing said of them
pub fn candidates_page(
    candidates: &[&Candidate],
    photos: &HashMap<CandidateNumber, Photo>,
) -> Page {
    let blocks = candidates.iter().flat_map(|candidate| {
        let title = Block::plain(candidate.find().title());
        let photo = photos.get(&candidate.number()).map(photo_block);

        photo.into_iter().chain([title, candidate_buttons(candidate)]).collect::<Vec<_>>()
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

// a task's live message: its plan ticking off and each search's sources, with a Stop button while it goes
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
                .find(|(order, counterparty, _)| {
                    *order == search.order() && counterparty == source.counterparty()
                })
                .map_or(0, |(_, _, count)| *count);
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
        sources => format!("{what}: {}", sources.join(", ")),
    };
    Task::new(&text, search.is_done())
}

#[cfg(test)]
mod tests {
    use shopper_actions::testing::errand;
    use shopper_domain::candidate::{Find, FindingPlace, ItemId};
    use shopper_domain::errand::Stage;
    use shopper_domain::fact::Fact;
    use shopper_domain::goal::{
        Goal, GoalChange, NewInquiry, NewWant, Terms, WantChange, WantNumber,
    };
    use shopper_domain::market::Segment;
    use shopper_domain::needs::{Judged, Need, Weight};
    use shopper_domain::picks::{Fit, Glance, PassedOver};
    use shopper_domain::report::Answered;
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
        let needs = GoalChange {
            needs: Some(vec![
                Need::new("fits a wall of 2 m", Weight::Must, "the wall is 2 m"),
                Need::new("washable cover", Weight::Nice, ""),
            ]),
            ..GoalChange::default()
        };

        errand.changed(&needs, now).unwrap().into_parts().0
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
                "What you need of it:",
                "• fits a wall of 2 m, as the wall is 2 m",
                "• washable cover",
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
    fn a_question_is_answered_in_short_with_who_says_so_under_it() {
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

        let answer = ending_page(&told, &Ending::Told);
        let nothing = ending_page(&asking, &Ending::NothingFound);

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
                "Does it last?",
                "What breaks?",
                "The legs.",
                "Who says so: [A test, Jan 2026 https://example.com/tests/1]",
                "Is it washable?",
                "I found nothing on this.",
            ]
        );
        assert_eq!(
            lines(nothing.blocks()),
            [
                "Does it last?",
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

        let needs = errand.goal().needs();
        let pick = Pick::new(CandidateNumber::new(1), "Grey sofa", "It fits").with_judged(vec![
            Judged::new(&needs[0], Meets::Yes, "1.9 m wide"),
            Judged::new(&needs[1], Meets::Partly, "only the cushions").with_source(Some(legs())),
        ]);
        let picks = Picks::new("Take it.", vec![pick.clone()], Vec::new())
            .with_warnings(vec![Warning::new("Look at the legs.", legs())]);

        let header = ending_page(&errand, &Ending::Picked(picks));
        let picked = pick_page(&errand, 1, &pick, None);

        assert_eq!(
            lines(header.blocks()),
            [
                "sofa",
                "Take it.",
                "⚠️ Look at the legs. [A test, Jan 2026 https://example.com/tests/1]",
                "[🔔 Watch for new ones watch]",
            ]
        );
        assert_eq!(
            lines(picked.blocks()),
            [
                "1. Grey sofa · no price given",
                "Meets your needs: 83/100",
                "✓ fits a wall of 2 m: 1.9 m wide",
                "~ washable cover: only the cushions [A test, Jan 2026 https://example.com/tests/1]",
                "+ It fits",
                "[✅ liked/1] [❌ disliked/1]",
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
        let answer = ending_page(&answered, &Ending::Picked(picks));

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
                "A sofa that lasts",
                "Take it.",
                "Why I looked for these:",
                "• Leather takes claws best [A test, Jan 2026 https://example.com/tests/1]",
                "• Most cost 2,000 AED on Big shop",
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
            .with_judged(vec![
                Judged::new(&errand.goal().needs()[0], Meets::Partly, "2 m to the cm"),
                Judged::new(&errand.goal().needs()[1], Meets::Unknown, ""),
            ]);
        let second = Pick::new(number(1), "Blue, two seats", "It can be had today");
        let others = vec![PassedOver::new("Too wide", vec![number(3), number(4)])];
        let picks = Picks::new("I'd take the first.", vec![second, first], others);
        let photo = Photo::new("1.jpg", "image/jpeg", b"a photo".to_vec());

        let header = ending_page(&errand, &Ending::Picked(picks.clone()));
        let picked = (1..).zip(picks.picks()).map(|(place, pick)| {
            let photo = (place == 1).then_some(&photo);
            lines(pick_page(&errand, place, pick, photo).blocks())
        });
        let many = (3..=12)
            .map(|other| PassedOver::new(&format!("Costs {other},000 AED"), vec![number(other)]));
        let none = Ending::Picked(Picks::new("", Vec::new(), many.collect()));
        let none = ending_page(&errand, &none);

        assert_eq!(
            lines(header.blocks()),
            [
                "sofa",
                "I'd take the first.",
                "Why not the other 2:",
                "• Too wide: 2",
                "[🔔 Watch for new ones watch]",
            ]
        );
        assert_eq!(
            picked.collect::<Vec<_>>(),
            [
                vec![
                    "a photo",
                    "1. Grey, three seats · 900 AED (300 AED under like ones)",
                    "Meets your needs: 42/100",
                    "~ fits a wall of 2 m: 2 m to the cm",
                    "? washable cover: nobody says",
                    "+ The only one under 2 m",
                    "− No photo of the back",
                    "[Open https://shop.test/2] [✅ liked/2] [❌ disliked/2]",
                ],
                vec![
                    "2. Blue, two seats · no price given",
                    "+ It can be had today",
                    "[✅ liked/1] [❌ disliked/1]",
                ],
            ]
        );
        assert_eq!(
            lines(none.blocks()),
            [
                "sofa",
                "Of all I found, nothing would do.",
                "Why none of the 10:",
                "• Costs 3,000 AED: 1",
                "• Costs 4,000 AED: 1",
                "• Costs 5,000 AED: 1",
                "• Costs 6,000 AED: 1",
                "• Costs 7,000 AED: 1",
                "• further off: 5",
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
        let news = news_page(&answering, round, picks);
        let blue = pick_page(&answering, 1, &picks.picks()[0], None);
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
                "🔔 sofa: a new one",
                "The blue one is the same for 100 AED less.",
                "Your picks now:",
                "1. Blue sofa · 800 AED",
                "No longer picked: Grey sofa",
            ]
        );
        assert_eq!(
            lines(blue.blocks()),
            [
                "1. Blue sofa · 800 AED",
                "+ It fits for less",
                "[✅ liked/2] [❌ disliked/2]",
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

        let nothing = ending_page(&errand, &Ending::NothingFound);

        assert_eq!(
            lines(nothing.blocks()),
            [
                "grey sofa or blue sofa",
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
