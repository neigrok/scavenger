use std::collections::HashMap;

use shopper_actions::chat::{Button, Photo};
use shopper_domain::candidate::{Candidate, CandidateNumber, Mark};
use shopper_domain::errand::Errand;
use shopper_domain::picks::{Ending, PassedOver, Pick, Picks, Standing};
use shopper_domain::progress::{Look, Phase, Progress, SourceProgress, WantProgress};
use telegram_bot::messages::{Button as BotButton, Upload};
use telegram_bot::pages::{Block, Page, Span, Task};

// what a press carries back: which button it is, and beside a candidate its number
const STOP: &str = "stop";
const LIKED: &str = "liked";
const DISLIKED: &str = "disliked";

// how many reasons not to pick the others are told, those of the nearest misses: the rest only would tire their reader
const REASONS: usize = 8;

pub fn button_data(button: Button) -> String {
    match button {
        Button::Stop => STOP.to_owned(),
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
    if data == STOP {
        return Some(Button::Stop);
    }

    let (mark, candidate) = data.split_once('/')?;
    let mark = match mark {
        LIKED => Mark::Liked,
        DISLIKED => Mark::Disliked,
        _ => return None,
    };
    let candidate = CandidateNumber::new(candidate.parse().ok()?);

    Some(Button::Mark { candidate, mark })
}

// an errand under way as a checklist that ticks off; one that is over is a line, since its answer has its own message
pub fn progress_page(progress: &Progress) -> Page {
    let title = progress.title();
    let found = progress.found();

    let over = match progress.phase() {
        Phase::Searching | Phase::Choosing => None,
        Phase::Picked(0) => Some(format!("{title}: I looked at {found}, and none would do")),
        Phase::Picked(picked) => Some(format!("{title}: I looked at {found} and picked {picked}")),
        Phase::NothingFound => Some(format!("{title}: nothing found")),
        Phase::Failed => Some(format!("{title}: I couldn't finish")),
        Phase::Stopped => Some(format!("{title}: stopped")),
    };
    if let Some(over) = over {
        return Page::new().with_block(Block::plain(&over));
    }

    // one want is followed source by source; of several, each is a line
    let mut tasks = match progress.wants() {
        [want] => source_tasks(want),
        wants => wants.iter().map(want_task).collect(),
    };
    let choosing = match progress.phase() {
        Phase::Choosing => format!("Choosing among {found}…"),
        Phase::Searching
        | Phase::Picked(_)
        | Phase::NothingFound
        | Phase::Failed
        | Phase::Stopped => "Choosing the best few".to_owned(),
    };
    tasks.push(Task::new(&choosing, false));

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

fn source_tasks(want: &WantProgress) -> Vec<Task> {
    if want.sources().is_empty() && want.look() == Some(Look::Underway) {
        return vec![Task::new("Asking around…", false)];
    }

    let task = |source: &SourceProgress| {
        let title = source.title();
        let found = source.found();

        match (source.look(), found) {
            (Look::Underway, 0) => Task::new(&format!("{title}: looking…"), false),
            (Look::Underway, _) => Task::new(&format!("{title}: {found} so far…"), false),
            (Look::Over, 0) => Task::new(&format!("{title}: nothing"), true),
            (Look::CutShort, 0) => Task::new(&format!("{title}: nothing in time"), true),
            (Look::Over | Look::CutShort, _) => Task::new(&format!("{title}: {found} found"), true),
        }
    };

    want.sources().iter().map(task).collect()
}

fn want_task(want: &WantProgress) -> Task {
    let name = want.name();
    let found = want.found();

    match (want.look(), found) {
        (None, _) => Task::new(&format!("{name}: I couldn't ask around"), true),
        (Some(Look::Underway), 0) => Task::new(&format!("{name}: looking…"), false),
        (Some(Look::Underway), _) => Task::new(&format!("{name}: {found} so far…"), false),
        (Some(Look::Over | Look::CutShort), 0) => {
            Task::new(&format!("{name}: nothing found"), true)
        }
        (Some(Look::Over | Look::CutShort), _) => {
            Task::new(&format!("{name}: {found} found"), true)
        }
    }
}

// what an errand came to: the advice, then the few picked, each with what it takes to choose, and why not the others
pub fn ending_page(
    errand: &Errand,
    ending: &Ending,
    photos: &HashMap<CandidateNumber, Photo>,
) -> Page {
    let page = Page::new().with_block(Block::Heading(errand.goal().title().to_owned()));

    let picks = match ending {
        Ending::Picked(picks) => picks,
        Ending::NothingFound => {
            let progress = Progress::new(errand);
            let mut looked = Vec::new();
            for source in progress.wants().iter().flat_map(WantProgress::sources) {
                // two wants were looked for in the same places
                if !looked.contains(&source.title()) {
                    looked.push(source.title());
                }
            }

            let told = match looked.as_slice() {
                [] => "Nobody I can ask sells this.".to_owned(),
                titles => format!("I found nothing on {}.", titles.join(", ")),
            };
            return page.with_block(Block::plain(&told)).with_block(Block::plain(
                "Tell me what could be different, and I'll look again.",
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
    let page = (1..).zip(picks.picks()).fold(page, |page, (place, pick)| {
        pick_blocks(errand, place, pick, photos).into_iter().fold(page, Page::with_block)
    });

    match passed_over_block(picks) {
        Some(passed_over) => page.with_block(Block::Divider).with_block(passed_over),
        None => page,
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
    let price = pick.price().unwrap_or("no price given");
    let speaks_against = pick.speaks_against().map(|against| Block::plain(&format!("− {against}")));

    let checked = |standing: Standing| {
        let checks = pick.checks().iter().filter(|checked| checked.standing() == standing);
        checks.map(|checked| checked.what()).collect::<Vec<_>>().join("; ")
    };
    let checks = [
        ("The seller says", checked(Standing::Claimed)),
        ("Not said", checked(Standing::Unknown)),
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
    use shopper_domain::fact::Fact;
    use shopper_domain::goal::{Check, GoalChange, Weight};
    use shopper_domain::picks::Checked;
    use shopper_domain::search::{FinderId, OrderId};
    use telegram_bot::messages::Action;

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

    fn found(order: OrderId, finder: &str, slot: u64, url: Option<&str>) -> Fact {
        let finder = FinderId::new(finder);
        let place = FindingPlace::new(order, slot);
        let item = ItemId::found(&finder, None, place);

        Fact::Found(Find::new(item, finder, place, &format!("Sofa {slot}"), url))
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

    fn finders(titles: &[&str]) -> Vec<(FinderId, String)> {
        let finder = |title: &&str| (FinderId::new(title), title.to_string());

        titles.iter().map(finder).collect()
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
                    finders: finders(&["Big shop", "Small shop", "Car shop", "Old shop"]),
                },
                Fact::SourceRefused {
                    order,
                    finder: FinderId::new("Car shop"),
                    reason: "I only know cars".to_owned(),
                },
                found(order, "Big shop", 1, None),
                found(order, "Small shop", 2, None),
                Fact::SourceDone {
                    order,
                    finder: FinderId::new("Small shop"),
                },
            ],
        );
        let choosing = told(looking.clone(), &[Fact::OrderEnded(order)]);
        let stopped = told(looking.clone(), &[Fact::Stopped]);

        let [asking, looking, choosing, stopped] = [asking, looking, choosing, stopped]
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
            looking[1..5],
            [
                "[ ] Big shop: 1 so far…",
                "[x] Small shop: 1 found",
                "[ ] Old shop: looking…",
                "[ ] Choosing the best few",
            ]
        );
        assert_eq!(choosing[4], "[ ] Choosing among 2…");
        assert_eq!(stopped, ["sofa: stopped"]);
    }

    #[test]
    fn several_wants_are_a_line_each_with_what_was_found_for_them() {
        let errand = sofa_errand(&["grey sofa", "blue sofa", "red sofa"]);
        let [grey, blue] = [0, 1].map(|want: usize| errand.searches()[want].order());
        let errand = told(
            errand,
            &[
                Fact::Asked {
                    order: grey,
                    finders: finders(&["Big shop"]),
                },
                found(grey, "Big shop", 1, None),
                found(grey, "Big shop", 2, None),
                Fact::OrderEnded(blue),
            ],
        );

        let lines = lines(progress_page(&Progress::new(&errand)).blocks());

        assert_eq!(
            lines[1..4],
            [
                "[ ] grey sofa: 2 so far…",
                "[x] blue sofa: nothing found",
                "[ ] red sofa: looking…",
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
                "*1. Grey, three seats* · 900 AED",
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
            ]
        );
    }

    #[test]
    fn an_errand_that_found_nothing_tells_where_it_looked() {
        let errand = sofa_errand(&["grey sofa", "blue sofa"]);
        let orders = [0, 1].map(|want: usize| errand.searches()[want].order());
        let facts = orders.map(|order| Fact::Asked {
            order,
            finders: finders(&["Big shop"]),
        });
        let errand = told(errand, &facts);

        let nothing = ending_page(&errand, &Ending::NothingFound, &HashMap::new());

        assert_eq!(
            lines(nothing.blocks()),
            [
                "# grey sofa or blue sofa",
                "I found nothing on Big shop.",
                "Tell me what could be different, and I'll look again.",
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
