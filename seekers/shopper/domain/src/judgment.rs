use crate::card::{Card, CardFace};
use crate::request::{Request, RequestId};
use crate::sighting::{FindingPlace, ItemId, Sighting, TextDigest};

// what the judge makes of an item for a request
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ruling {
    Fits,
    Misses,
    // it is the same thing as another item that fits
    Repeats(ItemId),
}

// what the judge says of an item, in the words its person reads
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opinion {
    ruling: Ruling,
    reason: String,
    // what changed since it was judged before, when the person would care
    change: Option<String>,
    // what tells this very thing from others like it, so the judge knows it again elsewhere
    recognized_by: String,
}

impl Opinion {
    pub fn new(ruling: Ruling, reason: &str, change: Option<&str>, recognized_by: &str) -> Self {
        Self {
            ruling,
            reason: reason.to_owned(),
            change: change.map(str::to_owned),
            recognized_by: recognized_by.to_owned(),
        }
    }

    pub fn ruling(&self) -> Ruling {
        self.ruling
    }

    pub fn reason(&self) -> &str {
        &self.reason
    }

    pub fn change(&self) -> Option<&str> {
        self.change.as_deref()
    }

    pub fn recognized_by(&self) -> &str {
        &self.recognized_by
    }
}

// the judge's opinion, with the request's revision and the sighting it was formed on
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    opinion: Opinion,
    revision: u32,
    place: FindingPlace,
    text: TextDigest,
}

impl Verdict {
    pub fn new(opinion: Opinion, revision: u32, place: FindingPlace, text: TextDigest) -> Self {
        Self {
            opinion,
            revision,
            place,
            text,
        }
    }

    pub fn opinion(&self) -> &Opinion {
        &self.opinion
    }

    pub fn revision(&self) -> u32 {
        self.revision
    }

    pub fn place(&self) -> FindingPlace {
        self.place
    }

    pub fn text(&self) -> &TextDigest {
        &self.text
    }
}

// what the person pressed, which stands over the judge's word
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Liked,
    Disliked,
}

// whether the judge still has to read the newest sighting
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    Waiting,
    Done,
}

// whether the person was shown the item, and whether a card is due
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Showing {
    Never,
    Due,
    Shown,
    DueAgain,
}

// whether an item suits a request: what the judge said, what the person did, and what either still waits for
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Judgment {
    request: RequestId,
    // the newest sighting of its item
    sighting: Sighting,
    reading: Reading,
    verdict: Option<Verdict>,
    mark: Option<Mark>,
    showing: Showing,
    // counts the times it was put, so a change made to an older one is refused
    version: u32,
}

impl Judgment {
    pub fn new(request: RequestId, sighting: Sighting) -> Self {
        Self {
            request,
            sighting,
            reading: Reading::Waiting,
            verdict: None,
            mark: None,
            showing: Showing::Never,
            version: 1,
        }
    }

    // a judgment as it was kept, all it has been through since its item was first seen
    pub fn restored(
        self,
        reading: Reading,
        verdict: Option<Verdict>,
        mark: Option<Mark>,
        showing: Showing,
        version: u32,
    ) -> Self {
        Self {
            reading,
            verdict,
            mark,
            showing,
            version,
            ..self
        }
    }

    pub fn with_version(self, version: u32) -> Self {
        Self { version, ..self }
    }

    // once its item is seen again, for a request now at `revision`: the judge reads it only for a reason
    pub fn seen(self, sighting: Sighting, revision: u32) -> Self {
        // one no newer than the one it holds was taken before
        if sighting.seen_at() <= self.sighting.seen_at() {
            return self;
        }

        let same_text = self.verdict.as_ref().map(|verdict| &verdict.text == sighting.text());
        let same_revision = self.verdict.as_ref().map(|verdict| verdict.revision == revision);

        let reading = match (self.mark, same_text, same_revision) {
            (Some(Mark::Disliked), _, _) => Reading::Done,
            (Some(Mark::Liked), Some(true), _) => Reading::Done,
            (None, Some(true), Some(true)) => Reading::Done,
            (Some(Mark::Liked) | None, _, _) => Reading::Waiting,
        };

        Self {
            sighting,
            reading,
            ..self
        }
    }

    // once the judge read its newest sighting for the request at `revision`
    pub fn judged(self, opinion: Opinion, revision: u32) -> Self {
        let fits = opinion.ruling == Ruling::Fits;
        let changed = opinion.change.is_some();

        let showing = match (self.mark, self.showing) {
            (Some(Mark::Disliked), showing) => showing.let_go(),
            // a person who liked it hears what changed, even that it no longer fits
            (Some(Mark::Liked), showing) if changed => showing.due(),
            (Some(Mark::Liked), showing) => showing.let_go(),
            (None, showing @ (Showing::Never | Showing::Due)) if fits => showing.due(),
            (None, showing @ (Showing::Shown | Showing::DueAgain)) if fits && changed => {
                showing.due()
            }
            (None, showing) => showing.let_go(),
        };
        let verdict = Verdict::new(
            opinion,
            revision,
            self.sighting.place(),
            self.sighting.text().clone(),
        );

        Self {
            reading: Reading::Done,
            verdict: Some(verdict),
            showing,
            ..self
        }
    }

    // it can't be judged as it was seen, so the others pass: its next sighting is judged instead
    pub fn passed_over(self) -> Self {
        Self {
            reading: Reading::Done,
            ..self
        }
    }

    pub fn marked(self, mark: Mark) -> Self {
        match mark {
            Mark::Liked => Self {
                mark: Some(mark),
                ..self
            },
            // it is never judged or shown again
            Mark::Disliked => Self {
                mark: Some(mark),
                reading: Reading::Done,
                showing: self.showing.let_go(),
                ..self
            },
        }
    }

    // once a card with this verdict is in the person's chat; a newer verdict is due a card of its own
    pub fn shown(self, verdict: &Verdict) -> Self {
        let showing = if self.verdict.as_ref() == Some(verdict) {
            Showing::Shown
        } else {
            self.showing.seen()
        };

        Self { showing, ..self }
    }

    // a card nobody will be sent: its request ended, or the chat refuses it for good
    pub fn without_card(self) -> Self {
        Self {
            showing: self.showing.let_go(),
            ..self
        }
    }

    pub fn fits(&self) -> bool {
        match (self.mark, &self.verdict) {
            (Some(Mark::Liked), _) => true,
            (Some(Mark::Disliked), _) => false,
            (None, Some(verdict)) => verdict.opinion.ruling == Ruling::Fits,
            (None, None) => false,
        }
    }

    // where the text it was judged on is, when its newest sighting reads otherwise
    pub fn changed_from(&self) -> Option<FindingPlace> {
        let verdict = self.verdict.as_ref()?;

        (&verdict.text != self.sighting.text()).then_some(verdict.place)
    }

    // what its card says: nothing before it is judged
    pub fn face(&self) -> Option<CardFace> {
        let opinion = self.verdict.as_ref()?.opinion();

        Some(CardFace::new(
            self.sighting.title(),
            opinion.reason(),
            opinion.change(),
            self.sighting.url(),
        ))
    }

    pub fn request(&self) -> RequestId {
        self.request
    }

    pub fn item(&self) -> ItemId {
        self.sighting.item()
    }

    pub fn sighting(&self) -> &Sighting {
        &self.sighting
    }

    pub fn reading(&self) -> Reading {
        self.reading
    }

    pub fn verdict(&self) -> Option<&Verdict> {
        self.verdict.as_ref()
    }

    pub fn mark(&self) -> Option<Mark> {
        self.mark
    }

    pub fn showing(&self) -> Showing {
        self.showing
    }

    pub fn version(&self) -> u32 {
        self.version
    }
}

impl Showing {
    fn due(self) -> Self {
        match self {
            Showing::Never | Showing::Due => Showing::Due,
            Showing::Shown | Showing::DueAgain => Showing::DueAgain,
        }
    }

    fn let_go(self) -> Self {
        match self {
            Showing::Never | Showing::Due => Showing::Never,
            Showing::Shown | Showing::DueAgain => Showing::Shown,
        }
    }

    // the person has seen the item, and what is due is due still
    fn seen(self) -> Self {
        match self {
            Showing::Never | Showing::Shown => Showing::Shown,
            Showing::Due | Showing::DueAgain => Showing::DueAgain,
        }
    }
}

// how a request's items stand, each counted once, and how many of them were judged before its latest change
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub waiting: usize,
    pub fit: usize,
    pub miss: usize,
    pub repeat: usize,
    pub liked: usize,
    pub disliked: usize,
    pub stale: usize,
}

// the judgments on some requests, oldest sighting first
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Judgments(Vec<Judgment>);

impl Judgments {
    // how many of a person's own judgments the judge reads as examples
    const EXAMPLES: usize = 20;

    pub fn new(mut judgments: Vec<Judgment>) -> Self {
        judgments.sort_by_key(|judgment| judgment.sighting.seen_at());

        Self(judgments)
    }

    pub fn mark(&self, card: &Card) -> Option<Mark> {
        let shown = self
            .0
            .iter()
            .find(|judgment| judgment.request == card.request() && judgment.item() == card.item());

        shown?.mark
    }

    // the items that fit a request, which another may repeat
    pub fn fitting(&self, request: RequestId, but: ItemId) -> Vec<&Judgment> {
        let others = self.0.iter().filter(|judgment| judgment.item() != but);

        others.filter(|judgment| judgment.request == request && judgment.fits()).collect()
    }

    // what its person pressed on a request's newest items
    pub fn examples(&self, request: RequestId) -> Vec<&Judgment> {
        let marked = self
            .0
            .iter()
            .filter(|judgment| judgment.request == request && judgment.mark.is_some())
            .collect::<Vec<_>>();
        let skipped = marked.len().saturating_sub(Self::EXAMPLES);

        marked.into_iter().skip(skipped).collect()
    }

    pub fn tally(&self, request: &Request) -> Tally {
        let mut tally = Tally::default();

        for judgment in self.0.iter().filter(|judgment| judgment.request == request.id()) {
            let verdict = judgment.verdict.as_ref();
            let stale = verdict.is_some_and(|verdict| verdict.revision < request.revision());
            if judgment.mark.is_none() && stale {
                tally.stale += 1;
            }

            let count = match (judgment.mark, verdict.map(|verdict| verdict.opinion.ruling)) {
                (Some(Mark::Liked), _) => &mut tally.liked,
                (Some(Mark::Disliked), _) => &mut tally.disliked,
                (None, None) => &mut tally.waiting,
                (None, Some(Ruling::Fits)) => &mut tally.fit,
                (None, Some(Ruling::Misses)) => &mut tally.miss,
                (None, Some(Ruling::Repeats(_))) => &mut tally.repeat,
            };
            *count += 1;
        }

        tally
    }
}

#[cfg(test)]
mod tests {
    use time::OffsetDateTime;
    use time::macros::datetime;
    use uuid::uuid;

    use super::*;
    use crate::message::MessageNumber;
    use crate::people::TelegramId;
    use crate::request::{Change, Terms, TurnId};

    fn sofa_seen(at: OffsetDateTime, slot: u64, text: &str) -> Sighting {
        let order = uuid!("11111111-1111-1111-1111-111111111111");

        Sighting::new(
            ItemId::referenced("big-shop", "sofa"),
            FindingPlace::new(order, slot),
            at,
            "Grey sofa",
            None,
            TextDigest::new(text),
        )
    }

    fn line(judgment: &Judgment) -> String {
        format!("{:?}, {:?}", judgment.reading, judgment.showing)
    }

    #[test]
    fn a_sighting_is_judged_only_for_a_reason() {
        let request = TurnId::new(
            TelegramId::new(1),
            TelegramId::new(100),
            MessageNumber::new(8),
        )
        .request(1);
        let monday = datetime!(2026-01-05 10:00 UTC);
        let tuesday = datetime!(2026-01-06 10:00 UTC);

        let first = Judgment::new(request, sofa_seen(monday, 1, "500 AED"));
        let fits = Opinion::new(Ruling::Fits, "Grey, as you asked", None, "3 seats");
        let judged = first.clone().judged(fits, 1);
        let liked = judged.clone().marked(Mark::Liked);
        let disliked = judged.clone().marked(Mark::Disliked);

        let same = sofa_seen(tuesday, 2, "500 AED");
        let cheaper = sofa_seen(tuesday, 2, "400 AED");
        let taken_twice = sofa_seen(monday, 1, "400 AED");
        let cases = [
            ("never judged", &first, &same, 1),
            ("the same again", &judged, &same, 1),
            ("the same, its request revised", &judged, &same, 2),
            ("changed", &judged, &cheaper, 1),
            ("changed, but taken before", &judged, &taken_twice, 1),
            ("liked, the same, its request revised", &liked, &same, 2),
            ("liked, changed", &liked, &cheaper, 1),
            (
                "disliked, changed, its request revised",
                &disliked,
                &cheaper,
                2,
            ),
        ];
        let lines = cases.map(|(name, judgment, sighting, revision)| {
            let seen = judgment.clone().seen(sighting.clone(), revision);
            let changed = seen.changed_from().map(FindingPlace::slot);

            format!("{name}: {:?}, changed from {changed:?}", seen.reading)
        });

        assert_eq!(
            lines,
            [
                "never judged: Waiting, changed from None",
                "the same again: Done, changed from None",
                "the same, its request revised: Waiting, changed from None",
                "changed: Waiting, changed from Some(1)",
                "changed, but taken before: Done, changed from None",
                "liked, the same, its request revised: Done, changed from None",
                "liked, changed: Waiting, changed from Some(1)",
                "disliked, changed, its request revised: Done, changed from Some(1)",
            ]
        );
    }

    #[test]
    fn an_item_is_shown_once_and_again_only_for_a_change_its_person_would_care_about() {
        let request = TurnId::new(
            TelegramId::new(1),
            TelegramId::new(100),
            MessageNumber::new(8),
        )
        .request(1);
        let monday = datetime!(2026-01-05 10:00 UTC);
        let other = ItemId::referenced("small-shop", "sofa");
        let opinion =
            |ruling, change| Opinion::new(ruling, "Grey, as you asked", change, "3 seats");

        let new = Judgment::new(request, sofa_seen(monday, 1, "500 AED"));
        let due = new.clone().judged(opinion(Ruling::Fits, None), 1);
        let shown = due.clone().shown(due.verdict().unwrap());
        let cheaper = opinion(Ruling::Fits, Some("Down to 400 AED"));
        let gone = opinion(Ruling::Misses, Some("It is sold"));

        let cases = [
            ("it fits", due.clone()),
            (
                "it misses",
                new.clone().judged(opinion(Ruling::Misses, None), 1),
            ),
            (
                "it repeats",
                new.clone().judged(opinion(Ruling::Repeats(other), None), 1),
            ),
            (
                "it no longer fits before it is shown",
                due.clone().judged(gone.clone(), 1),
            ),
            (
                "it is disliked before it is shown",
                due.clone().marked(Mark::Disliked),
            ),
            ("shown", shown.clone()),
            (
                "shown, and still fits",
                shown.clone().judged(opinion(Ruling::Fits, None), 2),
            ),
            (
                "shown, and cheaper",
                shown.clone().judged(cheaper.clone(), 1),
            ),
            ("shown, and sold", shown.clone().judged(gone.clone(), 1)),
            (
                "liked, and sold",
                shown.clone().marked(Mark::Liked).judged(gone, 1),
            ),
            ("cheaper while its card was sent", {
                let newer = due.clone().judged(cheaper, 1);
                newer.shown(due.verdict().unwrap())
            }),
        ];
        let lines = cases.map(|(name, judgment)| format!("{name}: {}", line(&judgment)));

        assert_eq!(
            lines,
            [
                "it fits: Done, Due",
                "it misses: Done, Never",
                "it repeats: Done, Never",
                "it no longer fits before it is shown: Done, Never",
                "it is disliked before it is shown: Done, Never",
                "shown: Done, Shown",
                "shown, and still fits: Done, Shown",
                "shown, and cheaper: Done, DueAgain",
                "shown, and sold: Done, Shown",
                "liked, and sold: Done, DueAgain",
                "cheaper while its card was sent: Done, DueAgain",
            ]
        );
    }

    #[test]
    fn a_request_counts_each_item_once_and_hands_the_judge_its_fits_and_examples() {
        let john = TelegramId::new(100);
        let turn = TurnId::new(TelegramId::new(1), john, MessageNumber::new(8));
        let request = Request::new(turn.request(1), john, Terms::new(r#"{"want":"sofa"}"#), "");
        let order = uuid!("11111111-1111-1111-1111-111111111111");
        let seen = |slot: u64| {
            let place = FindingPlace::new(order, slot);
            let at = datetime!(2026-01-05 10:00 UTC) + time::Duration::minutes(slot as i64);
            let title = format!("Sofa {slot}");

            Judgment::new(
                request.id(),
                Sighting::new(
                    ItemId::unreferenced(place),
                    place,
                    at,
                    &title,
                    None,
                    TextDigest::new("a sofa"),
                ),
            )
        };
        let judged = |slot: u64, ruling| {
            seen(slot).judged(Opinion::new(ruling, "Because", None, "3 seats"), 1)
        };

        let first = judged(1, Ruling::Fits);
        let judgments = Judgments::new(vec![
            seen(6),
            judged(5, Ruling::Misses).marked(Mark::Liked),
            judged(4, Ruling::Fits).marked(Mark::Disliked),
            judged(3, Ruling::Repeats(first.item())),
            judged(2, Ruling::Misses),
            first.clone(),
        ]);
        let no_leather = Change::Revise {
            terms: None,
            notes: Some("No leather".to_owned()),
        };
        let revised = request.clone().changed(&no_leather).unwrap();

        let titles = |judgments: Vec<&Judgment>| {
            judgments
                .iter()
                .map(|judgment| judgment.sighting.title().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            judgments.tally(&revised),
            Tally {
                waiting: 1,
                fit: 1,
                miss: 1,
                repeat: 1,
                liked: 1,
                disliked: 1,
                stale: 3,
            }
        );
        assert_eq!(judgments.tally(&request).stale, 0);
        assert_eq!(
            titles(judgments.fitting(request.id(), seen(6).item())),
            ["Sofa 1", "Sofa 5"]
        );
        assert_eq!(
            titles(judgments.fitting(request.id(), first.item())),
            ["Sofa 5"]
        );
        assert_eq!(
            titles(judgments.examples(request.id())),
            ["Sofa 4", "Sofa 5"]
        );
    }
}
