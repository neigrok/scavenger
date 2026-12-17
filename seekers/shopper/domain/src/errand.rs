use std::cmp::Reverse;
use std::fmt;

use time::{Duration, OffsetDateTime};
use uuid::{Uuid, uuid};

use crate::batch::{Batch, Outcome, Write};
use crate::candidate::{Candidate, CandidateNumber, Mark};
use crate::fact::Fact;
use crate::goal::{Goal, GoalChange, GoalError, Inquiry, Want};
use crate::message::MessageNumber;
use crate::people::TelegramId;
use crate::picks::{Ending, Glance, PassedOver, Picks, Shortlist};
use crate::report::Report;
use crate::search::{OrderId, Search, SearchState, Sought, SourceState};
use crate::step::{Step, Work};

// the namespace the shopper's turns are named in
const TURNS: Uuid = uuid!("6f927864-1f04-4c93-9f83-3b2c260a2804");

// one turn of the agent, named by the first message it answers: cut off and taken again, it is the same turn
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TurnId(Uuid);

impl TurnId {
    pub fn new(bot: TelegramId, person: TelegramId, first: MessageNumber) -> Self {
        let name = format!("{bot}/{person}/{}", first.value());

        Self(Uuid::new_v5(&TURNS, name.as_bytes()))
    }

    // the id of the n-th errand the turn starts, the same however often the turn is taken
    pub fn errand(self, nth: u32) -> ErrandId {
        ErrandId(Uuid::new_v5(&self.0, format!("start/{nth}").as_bytes()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ErrandId(Uuid);

impl ErrandId {
    pub fn new(id: Uuid) -> Self {
        Self(id)
    }

    pub fn uuid(self) -> Uuid {
        self.0
    }

    // the order that looks for a want as it stands
    pub fn order(self, want: &Want) -> OrderId {
        let name = format!("ask/{}/{}", want.number().value(), want.revision());

        OrderId::new(Uuid::new_v5(&self.0, name.as_bytes()))
    }

    // the order that asks for a report on an inquiry
    pub fn report_order(self, inquiry: &Inquiry) -> OrderId {
        let name = format!("report/{}/{}", inquiry.number().value(), inquiry.revision());

        OrderId::new(Uuid::new_v5(&self.0, name.as_bytes()))
    }
}

impl fmt::Display for ErrandId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

// how far an errand is, with what it goes on from there
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    // its wants and inquiries are looked for; whatever came by then is looked at again at wakes_at
    Searching { wakes_at: OffsetDateTime },
    Sifting,
    Comparing(Shortlist),
    Answering(Ending),
    Answered(Ending),
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ChangeError {
    #[error("errand {0} was stopped, and a stopped errand never changes: start a new one")]
    Stopped(ErrandId),
    #[error("errand {errand} can't change so: {reason}")]
    Goal { errand: ErrandId, reason: GoalError },
}

// one thing a person is after, from its start to its answer: it is told a fact at a time, and says what it needs next
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Errand {
    id: ErrandId,
    person: TelegramId,
    goal: Goal,
    stage: Stage,
    // one for each revision of each want and of each inquiry, those of no matter by now among them
    searches: Vec<Search>,
    // all it was ever brought, numbered as they came
    candidates: Vec<Candidate>,
    started_at: OffsetDateTime,
    // counts its changes, so one made to an older errand is refused
    version: u32,
}

impl Errand {
    // the most a person has open at once
    pub const MOST_OPEN: usize = 5;
    // how long every source that gets through is waited for, once there is something to choose from
    const PATIENCE: Duration = Duration::seconds(40);
    // how long the last of them are, while there is nothing
    const LONGEST: Duration = Duration::minutes(3);

    pub fn new(id: ErrandId, person: TelegramId, goal: Goal, started_at: OffsetDateTime) -> Self {
        Self {
            id,
            person,
            goal,
            stage: Stage::Searching {
                wakes_at: started_at,
            },
            searches: Vec::new(),
            candidates: Vec::new(),
            started_at,
            version: 1,
        }
    }

    // an errand as it was kept
    pub fn restored(
        self,
        stage: Stage,
        searches: Vec<Search>,
        candidates: Vec<Candidate>,
        version: u32,
    ) -> Self {
        Self {
            stage,
            searches,
            candidates,
            version,
            ..self
        }
    }

    pub fn started(self) -> Outcome {
        let now = self.started_at;
        let started = self.looked_for(now);

        let mut batch = Batch::new();
        batch.write(Write::NewErrand(started.clone()));
        for step in started.steps(now) {
            batch.write(Write::NeededStep(step));
        }

        Outcome::new(started, batch)
    }

    // looked for from its new goal on, an answered errand too: what it has found for wants that stayed stays
    pub fn changed(self, change: &GoalChange, now: OffsetDateTime) -> Result<Outcome, ChangeError> {
        if self.stage == Stage::Stopped {
            return Err(ChangeError::Stopped(self.id));
        }

        let goal = self.goal.changed(change).map_err(|reason| ChangeError::Goal {
            errand: self.id,
            reason,
        })?;
        if goal == self.goal {
            return Ok(Outcome::new(self, Batch::new()));
        }

        let before = self.clone();
        let changed = Self { goal, ..self }.looked_for(now);

        Ok(changed.since(&before, now))
    }

    // takes a fact: one about an older goal, or an order it doesn't know, changes nothing
    pub fn told(self, fact: &Fact, now: OffsetDateTime) -> Outcome {
        let before = self.clone();
        let revision = self.goal.revision();

        let told = match fact {
            Fact::Stopped => match self.stage {
                Stage::Searching { .. }
                | Stage::Sifting
                | Stage::Comparing(_)
                | Stage::Answering(_) => self.at(Stage::Stopped),
                Stage::Answered(_) | Stage::Stopped => self,
            },
            Fact::Marked { candidate, mark } => {
                self.with_candidate(*candidate, |marked| marked.marked(*mark))
            }

            Fact::SourceLooking { order, finder } => self.with_search(*order, |search| {
                search.heard_from(finder, SourceState::Looking)
            }),
            Fact::SourceRefused {
                order,
                finder,
                reason,
            } => self.with_search(*order, |search| {
                let reason = reason.clone();
                search.heard_from(finder, SourceState::NotForThis { reason })
            }),
            Fact::SourceDone { order, finder } => self.with_search(*order, |search| {
                search.heard_from(finder, SourceState::Done)
            }),
            Fact::SourceFailing {
                order,
                finder,
                reason,
            } => self.with_search(*order, |search| {
                let reason = reason.clone();
                search.heard_from(finder, SourceState::Failing { reason })
            }),
            // it chooses among what it had when it began to, by the reports it had
            Fact::Found(_) | Fact::Reported { .. } if !self.is_searching() => self,
            Fact::Reported { order, report } => {
                self.with_search(*order, |search| search.reported(report))
            }
            Fact::Found(find) => {
                let order = find.place().order();
                let told = self.with_search(order, |search| search.brought_by(find.finder()));
                let known = told.candidates.iter().find(|known| known.find().item() == find.item());

                match known.map(Candidate::number) {
                    Some(known) => told.with_candidate(known, |known| known.found_again(find)),
                    None => {
                        let mut candidates = told.candidates;
                        let number = CandidateNumber::new(candidates.len() as u32 + 1);
                        candidates.push(Candidate::new(number, find.clone()));

                        Self { candidates, ..told }
                    }
                }
            }
            Fact::OrderEnded(order)
            | Fact::Cancelled(order)
            | Fact::Failed(Work::Cancel(order)) => self.with_search(*order, Search::closed),

            Fact::TimePassed => self,

            Fact::Asked { order, finders } => {
                self.with_search(*order, |search| search.asked(finders))
            }
            Fact::Failed(Work::Ask(order)) => self.with_search(*order, Search::failed),
            Fact::Sifted {
                revision: sifted,
                glances,
            } => match &self.stage {
                Stage::Sifting if *sifted == revision => {
                    let shortlist = self.shortlist(glances);
                    let next = match shortlist.kept().is_empty() {
                        true => {
                            let none = Picks::new("", Vec::new(), Vec::new()).after(&shortlist);
                            Stage::Answering(Ending::Picked(none))
                        }
                        false => Stage::Comparing(shortlist),
                    };
                    self.at(next)
                }
                Stage::Searching { .. }
                | Stage::Sifting
                | Stage::Comparing(_)
                | Stage::Answering(_)
                | Stage::Answered(_)
                | Stage::Stopped => self,
            },
            Fact::Compared {
                revision: compared,
                picks,
            } => match &self.stage {
                Stage::Comparing(shortlist) if *compared == revision => {
                    let picks = picks.clone().after(shortlist);
                    self.at(Stage::Answering(Ending::Picked(picks)))
                }
                Stage::Searching { .. }
                | Stage::Sifting
                | Stage::Comparing(_)
                | Stage::Answering(_)
                | Stage::Answered(_)
                | Stage::Stopped => self,
            },
            Fact::Failed(Work::Sift { revision: failed } | Work::Compare { revision: failed }) => {
                match &self.stage {
                    Stage::Sifting | Stage::Comparing(_) if *failed == revision => {
                        self.at(Stage::Answering(Ending::Failed))
                    }
                    Stage::Searching { .. }
                    | Stage::Sifting
                    | Stage::Comparing(_)
                    | Stage::Answering(_)
                    | Stage::Answered(_)
                    | Stage::Stopped => self,
                }
            }
            // an answer its chat refuses for good is as good as given: there is no one to give it to
            Fact::Answered {
                revision: answered, ..
            }
            | Fact::Failed(Work::Answer { revision: answered }) => match &self.stage {
                Stage::Answering(ending) if *answered == revision => {
                    let ending = ending.clone();
                    self.at(Stage::Answered(ending))
                }
                Stage::Searching { .. }
                | Stage::Sifting
                | Stage::Comparing(_)
                | Stage::Answering(_)
                | Stage::Answered(_)
                | Stage::Stopped => self,
            },
        };

        let (errand, mut batch) = told.settled(now).since(&before, now).into_parts();
        if let Fact::Answered { showing, .. } = fact {
            batch.write(Write::Showing(showing.clone()));
        }

        Outcome::new(errand, batch)
    }

    // what is missing now, worked out from what it knows and from nothing else
    pub fn needs(&self) -> Vec<Work> {
        let revision = self.goal.revision();
        let next = match self.stage {
            Stage::Searching { .. } | Stage::Answered(_) | Stage::Stopped => None,
            Stage::Sifting => Some(Work::Sift { revision }),
            Stage::Comparing(_) => Some(Work::Compare { revision }),
            Stage::Answering(_) => Some(Work::Answer { revision }),
        };

        // once it chooses, nothing more is looked for
        let orders = self.searches.iter().filter_map(|search| {
            let is_wanted = self.is_searching() && self.is_current(search);

            match (search.state(), is_wanted) {
                (SearchState::Due, true) => Some(Work::Ask(search.order())),
                (SearchState::Open, false) => Some(Work::Cancel(search.order())),
                (SearchState::Due, false)
                | (SearchState::Open, true)
                | (SearchState::Closed | SearchState::Failed, _) => None,
            }
        });

        orders.chain(next).collect()
    }

    // a search for a want or an inquiry as it stands now
    pub fn is_current(&self, search: &Search) -> bool {
        let order = search.order();

        match search.sought() {
            Sought::Things(_) => self.goal.wants().iter().any(|want| self.id.order(want) == order),
            Sought::Report { .. } => {
                let mut inquiries = self.goal.inquiries().iter();
                inquiries.any(|inquiry| self.id.report_order(inquiry) == order)
            }
        }
    }

    // what came of its inquiries so far, in their order
    pub fn reports(&self) -> Vec<&Report> {
        let current = self.searches.iter().filter(|search| self.is_current(search));

        current.flat_map(Search::reports).collect()
    }

    // the wants a candidate was found for, as they stand now
    pub fn wants_met(&self, candidate: &Candidate) -> Vec<&Want> {
        let wants = self.goal.wants().iter();

        wants.filter(|want| candidate.orders().contains(&self.id.order(want))).collect()
    }

    // what there is to choose from: found for a want as it stands, and not turned down by its person
    pub fn choices(&self) -> Vec<&Candidate> {
        self.candidates
            .iter()
            .filter(|candidate| candidate.mark() != Some(Mark::Disliked))
            .filter(|candidate| !self.wants_met(candidate).is_empty())
            .collect()
    }

    pub fn candidate(&self, number: CandidateNumber) -> Option<&Candidate> {
        self.candidates.iter().find(|candidate| candidate.number() == number)
    }

    // it still has something to do for its person
    pub fn is_open(&self) -> bool {
        match self.stage {
            Stage::Searching { .. }
            | Stage::Sifting
            | Stage::Comparing(_)
            | Stage::Answering(_) => true,
            Stage::Answered(_) | Stage::Stopped => false,
        }
    }

    fn is_searching(&self) -> bool {
        match self.stage {
            Stage::Searching { .. } => true,
            Stage::Sifting
            | Stage::Comparing(_)
            | Stage::Answering(_)
            | Stage::Answered(_)
            | Stage::Stopped => false,
        }
    }

    // when time alone may change what it needs
    pub fn wakes_at(&self) -> Option<OffsetDateTime> {
        match self.stage {
            Stage::Searching { wakes_at } => Some(wakes_at),
            Stage::Sifting
            | Stage::Comparing(_)
            | Stage::Answering(_)
            | Stage::Answered(_)
            | Stage::Stopped => None,
        }
    }

    // each want and inquiry that wasn't looked for as it stands gets a search, and what is there already counts at once
    fn looked_for(self, now: OffsetDateTime) -> Self {
        let mut searches = self.searches;

        let wants = self.goal.wants().iter().map(|want| {
            let things = Sought::Things(want.number());
            Search::new(self.id.order(want), things, want.revision(), now)
        });
        let inquiries = self.goal.inquiries().iter().map(|inquiry| {
            let report = Sought::report(inquiry.number());
            Search::new(
                self.id.report_order(inquiry),
                report,
                inquiry.revision(),
                now,
            )
        });

        for new in wants.chain(inquiries) {
            if searches.iter().all(|search| search.order() != new.order()) {
                searches.push(new);
            }
        }

        let stage = Stage::Searching { wakes_at: now };
        let searching = Self {
            stage,
            searches,
            ..self
        };

        searching.settled(now)
    }

    // whether the search is over: every source is done, or they were waited for long enough. One that keeps failing holds
    // up nothing found elsewhere; while there is nothing, what it may yet bring is waited for too
    fn settled(self, now: OffsetDateTime) -> Self {
        if self.wakes_at().is_none() {
            return self;
        }

        let searches = self.searches.iter().filter(|search| self.is_current(search));
        let searches = searches.collect::<Vec<_>>();
        let choices = self.choices().iter().map(|choice| choice.number()).collect::<Vec<_>>();

        let placed_at = searches.iter().map(|search| search.placed_at()).max().unwrap_or(now);
        let is_awaited = searches.iter().any(|search| search.is_awaited());
        let has_waited = now >= placed_at + Self::PATIENCE;

        if is_awaited && !has_waited {
            let wakes_at = placed_at + Self::PATIENCE;
            return self.at(Stage::Searching { wakes_at });
        }

        // reports help to choose, and only a question is answered with them
        let is_question = self.goal.is_question();
        let has_nothing = match is_question {
            true => self.reports().is_empty(),
            false => choices.is_empty(),
        };
        let needed = searches.iter().filter(|search| match search.sought() {
            Sought::Things(_) => true,
            Sought::Report { .. } => is_question,
        });
        let needed = needed.collect::<Vec<_>>();
        let is_done = needed.iter().all(|search| search.is_done());

        if has_nothing && !is_done && now < placed_at + Self::LONGEST {
            let wakes_at = placed_at + Self::LONGEST;
            return self.at(Stage::Searching { wakes_at });
        }
        if has_nothing {
            let ending = match needed.iter().any(|search| search.has_failed()) {
                true => Ending::Failed,
                false => Ending::NothingFound,
            };
            return self.at(Stage::Answering(ending));
        }

        if is_question {
            return self.at(Stage::Answering(Ending::Told));
        }
        if choices.len() <= Shortlist::MOST {
            return self.at(Stage::Comparing(Shortlist::new(choices, Vec::new())));
        }

        self.at(Stage::Sifting)
    }

    // the best of what would do, each want in its turn, so that all of them have their best compared; then why not the
    // others, the nearest to it first
    fn shortlist(&self, glances: &[Glance]) -> Shortlist {
        let mut best_first = glances.iter().collect::<Vec<_>>();
        best_first.sort_by_key(|glance| Reverse(glance.fit()));

        let would_do = best_first.iter().filter(|glance| glance.fit().would_do());
        let would_do = would_do
            .filter_map(|glance| self.candidate(glance.candidate()))
            .map(|candidate| (candidate.number(), self.wants_met(candidate)))
            .collect::<Vec<_>>();

        let mut kept = Vec::new();
        for place in 0..Shortlist::MOST {
            for want in self.goal.wants() {
                let mut of_want = would_do.iter().filter(|(_, wants)| wants.contains(&want));

                if let Some((candidate, _)) = of_want.nth(place)
                    && !kept.contains(candidate)
                {
                    kept.push(*candidate);
                }
            }
        }
        kept.truncate(Shortlist::MOST);

        let mut passed_over = Vec::<(&str, Vec<CandidateNumber>)>::new();
        for glance in best_first {
            if kept.contains(&glance.candidate()) {
                continue;
            }

            match passed_over.iter_mut().find(|(why, _)| *why == glance.why()) {
                Some((_, candidates)) => candidates.push(glance.candidate()),
                None => passed_over.push((glance.why(), vec![glance.candidate()])),
            }
        }
        let passed_over =
            passed_over.into_iter().map(|(why, candidates)| PassedOver::new(why, candidates));

        Shortlist::new(kept, passed_over.collect())
    }

    // the errand with all there is to keep of what changed since it was like this: nothing, when nothing did
    fn since(self, before: &Self, now: OffsetDateTime) -> Outcome {
        let mut batch = Batch::new();
        if &self == before {
            return Outcome::new(self, batch);
        }

        let changed = Self {
            version: self.version + 1,
            ..self
        };
        batch.write(Write::ChangedErrand(changed.clone()));
        for (index, candidate) in changed.candidates.iter().enumerate() {
            if before.candidates.get(index) != Some(candidate) {
                batch.write(Write::Candidate {
                    errand: changed.id,
                    candidate: candidate.clone(),
                });
            }
        }
        for step in changed.steps(now) {
            batch.write(Write::NeededStep(step));
        }

        Outcome::new(changed, batch)
    }

    fn steps(&self, now: OffsetDateTime) -> Vec<Step> {
        let needs = self.needs().into_iter();

        needs.map(|work| Step::new(self.id, self.person, work, now)).collect()
    }

    fn at(self, stage: Stage) -> Self {
        Self { stage, ..self }
    }

    fn with_search(self, order: OrderId, change: impl Fn(Search) -> Search) -> Self {
        let searches = self.searches.into_iter().map(|search| match search.order() == order {
            true => change(search),
            false => search,
        });

        Self {
            searches: searches.collect(),
            ..self
        }
    }

    fn with_candidate(
        self,
        number: CandidateNumber,
        change: impl Fn(Candidate) -> Candidate,
    ) -> Self {
        let candidates =
            self.candidates.into_iter().map(|candidate| match candidate.number() == number {
                true => change(candidate),
                false => candidate,
            });

        Self {
            candidates: candidates.collect(),
            ..self
        }
    }

    pub fn id(&self) -> ErrandId {
        self.id
    }

    pub fn person(&self) -> TelegramId {
        self.person
    }

    pub fn goal(&self) -> &Goal {
        &self.goal
    }

    pub fn stage(&self) -> &Stage {
        &self.stage
    }

    pub fn searches(&self) -> &[Search] {
        &self.searches
    }

    pub fn candidates(&self) -> &[Candidate] {
        &self.candidates
    }

    pub fn started_at(&self) -> OffsetDateTime {
        self.started_at
    }

    pub fn version(&self) -> u32 {
        self.version
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;
    use crate::candidate::{Find, FindingPlace, ItemId};
    use crate::goal::{NewInquiry, NewWant, Terms, WantChange, WantNumber};
    use crate::picks::{Fit, Pick};
    use crate::search::FinderId;
    use crate::showing::Showing;

    fn sofa_errand(nth: u32, wants: &[&str]) -> Errand {
        let turn = TurnId::new(
            TelegramId::new(1),
            TelegramId::new(100),
            MessageNumber::new(8),
        );
        let wants = wants
            .iter()
            .map(|want| NewWant::new(want, Terms::new(&format!(r#"{{"want":"{want}"}}"#))))
            .collect::<Vec<_>>();
        let goal = Goal::new("A sofa", &wants, &[], Vec::new(), "").unwrap();

        Errand::new(
            turn.errand(nth),
            TelegramId::new(100),
            goal,
            datetime!(2026-01-01 10:00 UTC),
        )
    }

    // the order of the want with this number, as it stands
    fn order(errand: &Errand, want: u32) -> OrderId {
        errand.id().order(errand.goal().find_want(WantNumber::new(want)).unwrap())
    }

    fn asked(order: OrderId, finders: &[&str]) -> Fact {
        let finders = finders.iter().map(|finder| (FinderId::new(finder), finder.to_string()));

        Fact::Asked {
            order,
            finders: finders.collect(),
        }
    }

    fn found(order: OrderId, finder: &str, reference: &str) -> Fact {
        let finder = FinderId::new(finder);
        let place = FindingPlace::new(order, 1);
        let item = ItemId::found(&finder, Some(reference), place);

        Fact::Found(Find::new(
            item,
            finder,
            place,
            &format!("Sofa {reference}"),
            None,
        ))
    }

    fn done(order: OrderId, finder: &str) -> Fact {
        Fact::SourceDone {
            order,
            finder: FinderId::new(finder),
        }
    }

    fn failing(order: OrderId, finder: &str) -> Fact {
        Fact::SourceFailing {
            order,
            finder: FinderId::new(finder),
            reason: "Turned away".to_owned(),
        }
    }

    fn answered(errand: &Errand) -> Fact {
        Fact::Answered {
            revision: errand.goal().revision(),
            showing: Showing::new(
                errand.person(),
                MessageNumber::new(501),
                errand.id(),
                Vec::new(),
            ),
        }
    }

    // tells an errand these facts, each so many seconds in
    fn told(errand: Errand, facts: &[(i64, Fact)]) -> Errand {
        facts.iter().fold(errand, |errand, (seconds, fact)| {
            let at = errand.started_at() + Duration::seconds(*seconds);

            errand.told(fact, at).into_parts().0
        })
    }

    // where it stands and what it needs, with each order by its want
    fn words(errand: &Errand) -> String {
        let name = |order: OrderId| {
            let search = errand.searches().iter().find(|search| search.order() == order).unwrap();
            let revision = search.revision();

            match search.sought() {
                Sought::Things(want) => format!("{}r{revision}", want.value()),
                Sought::Report { inquiry, .. } => format!("report {}r{revision}", inquiry.value()),
            }
        };
        let stage = match errand.stage() {
            Stage::Searching { wakes_at } => {
                format!(
                    "searching until {} s",
                    (*wakes_at - errand.started_at()).whole_seconds()
                )
            }
            Stage::Sifting => "sifting".to_owned(),
            Stage::Comparing(shortlist) => format!("comparing {}", shortlist.kept().len()),
            Stage::Answering(Ending::Picked(picks)) => {
                format!("answering with {}", picks.picks().len())
            }
            Stage::Answering(ending) => format!("answering {ending:?}"),
            Stage::Answered(_) => "answered".to_owned(),
            Stage::Stopped => "stopped".to_owned(),
        };
        let needs = errand.needs().into_iter().map(|work| match work {
            Work::Ask(order) => format!("ask {}", name(order)),
            Work::Cancel(order) => format!("cancel {}", name(order)),
            Work::Sift { revision } => format!("sift r{revision}"),
            Work::Compare { revision } => format!("compare r{revision}"),
            Work::Answer { revision } => format!("answer r{revision}"),
        });
        let needs = needs.collect::<Vec<_>>();

        match needs.is_empty() {
            true => stage,
            false => format!("{stage}: {}", needs.join(", ")),
        }
    }

    #[test]
    fn an_errand_goes_from_its_orders_to_its_answer_and_frees_the_finders_once_it_chooses() {
        let (errand, _) = sofa_errand(1, &["grey sofa"]).started().into_parts();
        let grey = order(&errand, 1);
        let refused = Fact::SourceRefused {
            order: grey,
            finder: FinderId::new("car-shop"),
            reason: "I only know cars".to_owned(),
        };
        let found_twelve =
            (1..=12).map(|number| found(grey, "big-shop", &number.to_string())).collect::<Vec<_>>();
        let glance = |number: u32, fit: u8, why: &str| {
            Glance::new(CandidateNumber::new(number), Fit::new(fit), why)
        };
        let sifted = Fact::Sifted {
            revision: 1,
            glances: vec![
                glance(1, 2, "Too big"),
                glance(3, 6, "Dear"),
                glance(7, 9, "Grey, fits"),
            ],
        };
        let compared = Fact::Compared {
            revision: 1,
            picks: Picks::new(
                "I'd take the first",
                vec![Pick::new(
                    CandidateNumber::new(7),
                    "Grey sofa",
                    "It fits the wall",
                )],
                vec![PassedOver::new("Sold", vec![CandidateNumber::new(3)])],
            ),
        };

        let mut lines = vec![words(&errand)];
        let mut errand = errand;
        // the log may tell of a finder before the step that asked it is finished
        let facts = [
            vec![refused, asked(grey, &["big-shop", "car-shop"])],
            found_twelve,
        ]
        .concat();
        errand = told(
            errand,
            &facts.into_iter().map(|fact| (5, fact)).collect::<Vec<_>>(),
        );
        lines.push(words(&errand));
        for fact in [
            done(grey, "big-shop"),
            sifted,
            compared,
            answered(&errand),
            Fact::Cancelled(grey),
        ] {
            errand = told(errand, &[(6, fact)]);
            lines.push(words(&errand));
        }

        let Stage::Answered(Ending::Picked(picks)) = errand.stage() else {
            unreachable!("it was answered with picks");
        };
        assert_eq!(
            lines,
            [
                "searching until 40 s: ask 1r1",
                "searching until 40 s",
                "sifting: cancel 1r1, sift r1",
                "comparing 2: cancel 1r1, compare r1",
                "answering with 1: cancel 1r1, answer r1",
                "answered: cancel 1r1",
                "answered",
            ]
        );
        assert_eq!(
            picks.passed_over().iter().map(PassedOver::why).collect::<Vec<_>>(),
            ["Sold", "Too big"]
        );
    }

    #[test]
    fn the_best_at_a_glance_are_compared_with_each_want_taking_its_turn_and_the_nearest_misses_told_first()
     {
        let (errand, _) = sofa_errand(1, &["grey sofa", "blue sofa"]).started().into_parts();
        let grey = order(&errand, 1);
        let blue = order(&errand, 2);
        let greys = (1..=12).map(|number| (2, found(grey, "big-shop", &number.to_string())));
        let blues = (13..=15).map(|number| (2, found(blue, "big-shop", &number.to_string())));
        let errand = told(errand, &greys.chain(blues).collect::<Vec<_>>());

        // every grey one would do, the later ones better, and one of the blue ones
        let glances = (1..=15).map(|number| {
            let (fit, why) = match number {
                1..=6 => (5, "Scratched"),
                7..=12 => (9, "Like new"),
                13 => (0, "A lamp"),
                14 => (3, "Too wide"),
                _ => (4, "Dear"),
            };
            Glance::new(CandidateNumber::new(number), Fit::new(fit), why)
        });
        let sifted = Fact::Sifted {
            revision: 1,
            glances: glances.collect(),
        };
        let sifting = told(
            errand,
            &[(3, Fact::OrderEnded(grey)), (3, Fact::OrderEnded(blue))],
        );
        let comparing = told(sifting, &[(9, sifted)]);

        let Stage::Comparing(shortlist) = comparing.stage() else {
            unreachable!("there is something to compare");
        };
        let numbers = |candidates: &[CandidateNumber]| {
            candidates.iter().map(|candidate| candidate.value()).collect::<Vec<_>>()
        };
        let passed_over = shortlist.passed_over().iter();
        assert_eq!(
            numbers(shortlist.kept()),
            [7, 15, 8, 9, 10, 11, 12, 1, 2, 3]
        );
        assert_eq!(
            passed_over
                .map(|passed| (passed.why(), numbers(passed.candidates())))
                .collect::<Vec<_>>(),
            [
                ("Scratched", vec![4, 5, 6]),
                ("Too wide", vec![14]),
                ("A lamp", vec![13]),
            ]
        );
    }

    #[test]
    fn two_wants_are_asked_for_apart_chosen_from_together_and_a_thing_found_for_both_is_one() {
        let (errand, _) = sofa_errand(1, &["grey sofa", "blue sofa"]).started().into_parts();
        let grey = order(&errand, 1);
        let blue = order(&errand, 2);

        let first = told(
            errand.clone(),
            &[
                (1, asked(grey, &["big-shop"])),
                (1, asked(blue, &["big-shop"])),
                (2, found(grey, "big-shop", "100")),
                (3, found(grey, "big-shop", "200")),
                (3, done(grey, "big-shop")),
                (4, found(blue, "big-shop", "200")),
            ],
        );
        let second = told(first.clone(), &[(5, done(blue, "big-shop"))]);

        let met = second.choices().into_iter().map(|candidate| {
            let wants = second.wants_met(candidate);
            let wants = wants.iter().map(|want| want.name()).collect::<Vec<_>>();
            format!("{}: {}", candidate.find().title(), wants.join(", "))
        });
        assert_eq!(
            [words(&errand), words(&first), words(&second)],
            [
                "searching until 40 s: ask 1r1, ask 2r1",
                "searching until 40 s",
                "comparing 2: cancel 1r1, cancel 2r1, compare r1",
            ]
        );
        assert_eq!(
            met.collect::<Vec<_>>(),
            ["Sofa 100: grey sofa", "Sofa 200: grey sofa, blue sofa"]
        );
    }

    #[test]
    fn a_source_that_never_finishes_is_waited_for_until_there_is_enough_to_choose_from_and_no_longer()
     {
        let (errand, _) = sofa_errand(1, &["grey sofa"]).started().into_parts();
        let grey = order(&errand, 1);
        let asked = (1, asked(grey, &["big-shop", "slow-shop"]));

        let nothing = told(errand, &[asked, (9, done(grey, "big-shop"))]);
        let waited = told(nothing.clone(), &[(40, Fact::TimePassed)]);
        let late = told(waited.clone(), &[(60, found(grey, "slow-shop", "100"))]);
        let too_late = told(late.clone(), &[(61, found(grey, "slow-shop", "200"))]);
        let never = told(waited.clone(), &[(180, Fact::TimePassed)]);

        assert_eq!(too_late, late);
        assert_eq!(
            [&nothing, &waited, &late, &never].map(words),
            [
                "searching until 40 s",
                "searching until 180 s",
                "comparing 1: cancel 1r1, compare r1",
                "answering NothingFound: cancel 1r1, answer r1",
            ]
        );
    }

    #[test]
    fn a_source_that_keeps_failing_holds_up_nothing_found_elsewhere_and_is_waited_for_when_it_gets_through()
     {
        let (errand, _) = sofa_errand(1, &["grey sofa"]).started().into_parts();
        let grey = order(&errand, 1);
        let errand = told(
            errand,
            &[
                (1, asked(grey, &["big-shop", "shut-shop"])),
                (6, failing(grey, "shut-shop")),
            ],
        );

        let elsewhere = told(
            errand.clone(),
            &[
                (7, found(grey, "big-shop", "100")),
                (9, done(grey, "big-shop")),
            ],
        );
        let nothing = told(errand.clone(), &[(9, done(grey, "big-shop"))]);
        let through = told(nothing.clone(), &[(21, found(grey, "shut-shop", "100"))]);
        let whole = told(
            through.clone(),
            &[
                (22, found(grey, "shut-shop", "200")),
                (23, done(grey, "shut-shop")),
            ],
        );
        let never = told(nothing.clone(), &[(180, Fact::TimePassed)]);
        let nowhere = told(
            errand.clone(),
            &[(9, failing(grey, "big-shop")), (180, Fact::TimePassed)],
        );

        assert_eq!(
            [
                &errand, &elsewhere, &nothing, &through, &whole, &never, &nowhere
            ]
            .map(words),
            [
                "searching until 40 s",
                "comparing 1: cancel 1r1, compare r1",
                "searching until 180 s",
                "searching until 40 s",
                "comparing 2: cancel 1r1, compare r1",
                "answering NothingFound: cancel 1r1, answer r1",
                "answering Failed: cancel 1r1, answer r1",
            ]
        );
    }

    #[test]
    fn a_goal_changed_halfway_asks_for_what_changed_alone_and_lets_go_of_what_was_made_for_the_old_one()
     {
        let (errand, _) = sofa_errand(1, &["grey sofa", "blue sofa"]).started().into_parts();
        let grey = order(&errand, 1);
        let blue = order(&errand, 2);
        let comparing = told(
            errand,
            &[
                (1, asked(grey, &["big-shop"])),
                (1, asked(blue, &["big-shop"])),
                (2, found(grey, "big-shop", "100")),
                (2, found(blue, "big-shop", "200")),
                (3, done(grey, "big-shop")),
                (3, done(blue, "big-shop")),
            ],
        );
        let compared = Fact::Compared {
            revision: 1,
            picks: Picks::new("Either", Vec::new(), Vec::new()),
        };

        let cheaper = GoalChange {
            changed: vec![WantChange {
                number: WantNumber::new(1),
                name: None,
                terms: Some(Terms::new(r#"{"want":"grey sofa under 500"}"#)),
            }],
            ..GoalChange::default()
        };
        let at = comparing.started_at() + Duration::seconds(10);
        let (changed, _) = comparing.clone().changed(&cheaper, at).unwrap().into_parts();
        let too_late = told(changed.clone(), &[(12, compared)]);
        let found_again = told(
            too_late.clone(),
            &[
                (13, asked(order(&changed, 1), &["big-shop"])),
                (14, found(order(&changed, 1), "big-shop", "100")),
                (15, done(order(&changed, 1), "big-shop")),
            ],
        );

        // what was found for the want that changed is out until it is found for it again
        let choices = [&comparing, &changed, &found_again].map(|errand| errand.choices().len());
        assert_eq!(
            [&comparing, &changed, &too_late, &found_again].map(words),
            [
                "comparing 2: cancel 1r1, cancel 2r1, compare r1",
                "searching until 50 s: cancel 1r1, ask 1r2",
                "searching until 50 s: cancel 1r1, ask 1r2",
                "comparing 2: cancel 1r1, cancel 2r1, cancel 1r2, compare r2",
            ]
        );
        assert_eq!(choices, [2, 1, 2]);
        assert_eq!(found_again.candidates().len(), 2);
    }

    #[test]
    fn an_answered_errand_whose_notes_change_chooses_again_from_what_it_has_without_asking_anyone()
    {
        let (errand, _) = sofa_errand(1, &["grey sofa"]).started().into_parts();
        let grey = order(&errand, 1);
        let picks = Picks::new("The first", Vec::new(), Vec::new());
        let disliked = Fact::Marked {
            candidate: CandidateNumber::new(1),
            mark: Mark::Disliked,
        };
        let answered = told(
            errand.clone(),
            &[
                (1, asked(grey, &["big-shop"])),
                (2, found(grey, "big-shop", "100")),
                (2, found(grey, "big-shop", "200")),
                (3, done(grey, "big-shop")),
                (4, Fact::Compared { revision: 1, picks }),
                (5, answered(&errand)),
                (6, Fact::Cancelled(grey)),
                (7, disliked),
            ],
        );

        let no_leather = GoalChange {
            notes: Some("No leather".to_owned()),
            ..GoalChange::default()
        };
        let at = answered.started_at() + Duration::minutes(5);
        let (again, _) = answered.clone().changed(&no_leather, at).unwrap().into_parts();
        let unchanged = again.clone().changed(&no_leather, at).unwrap();

        assert_eq!(words(&answered), "answered");
        assert_eq!(words(&again), "comparing 1: compare r2");
        assert_eq!(unchanged, Outcome::new(again, Batch::new()));
    }

    #[test]
    fn errands_whose_facts_are_mixed_go_on_apart_and_a_stopped_one_needs_only_its_orders_cancelled()
    {
        let (safari, _) = sofa_errand(1, &["grey sofa"]).started().into_parts();
        let cruiser = sofa_errand(2, &["blue sofa"]).started().into_parts().0;
        let safaris = order(&safari, 1);
        let cruisers = order(&cruiser, 1);
        let facts = [
            (1, asked(safaris, &["big-shop"])),
            (2, asked(cruisers, &["big-shop"])),
            (3, found(safaris, "big-shop", "100")),
            (4, found(cruisers, "big-shop", "100")),
            (5, done(cruisers, "big-shop")),
        ];

        let safari = told(safari, &facts);
        let cruiser = told(cruiser, &facts);
        let stopped = told(safari.clone(), &[(6, Fact::Stopped)]);
        let ended = told(stopped.clone(), &[(7, Fact::Cancelled(safaris))]);
        let no_leather = GoalChange {
            notes: Some("No leather".to_owned()),
            ..GoalChange::default()
        };
        let revived = ended.clone().changed(&no_leather, ended.started_at());

        assert_eq!(
            [&safari, &cruiser, &stopped, &ended].map(words),
            [
                "searching until 40 s",
                "comparing 1: cancel 1r1, compare r1",
                "stopped: cancel 1r1",
                "stopped",
            ]
        );
        assert_eq!(revived, Err(ChangeError::Stopped(ended.id())));
    }

    #[test]
    fn a_report_is_waited_for_beside_the_things_and_goes_without_saying_when_it_is_late() {
        let sturdy = NewInquiry::new("Grey sofa", &["What breaks?".to_owned()]);
        let wants = [NewWant::new(
            "grey sofa",
            Terms::new(r#"{"want":"grey sofa"}"#),
        )];
        let goal = Goal::new("A sofa", &wants, &[sturdy], Vec::new(), "").unwrap();
        let plain = sofa_errand(1, &["grey sofa"]);
        let errand = Errand::new(plain.id(), plain.person(), goal, plain.started_at());

        let (errand, _) = errand.started().into_parts();
        let grey = order(&errand, 1);
        let inquired = errand.id().report_order(&errand.goal().inquiries()[0]);
        let reported = Fact::Reported {
            order: inquired,
            report: Report::new("Grey sofa", Vec::new()),
        };

        let found = told(
            errand.clone(),
            &[
                (1, asked(grey, &["big-shop"])),
                (1, asked(inquired, &["library"])),
                (2, found(grey, "big-shop", "100")),
                (3, done(grey, "big-shop")),
            ],
        );
        let in_time = told(
            found.clone(),
            &[(9, reported.clone()), (9, done(inquired, "library"))],
        );
        let late = told(found.clone(), &[(40, Fact::TimePassed), (41, reported)]);
        let nothing_to_buy = told(
            errand.clone(),
            &[
                (1, asked(grey, &["big-shop"])),
                (1, asked(inquired, &["library"])),
                (3, done(grey, "big-shop")),
                (40, Fact::TimePassed),
            ],
        );

        assert_eq!(
            [&errand, &found, &in_time, &late, &nothing_to_buy].map(words),
            [
                "searching until 40 s: ask 1r1, ask report 1r1",
                "searching until 40 s",
                "comparing 1: cancel 1r1, cancel report 1r1, compare r1",
                "comparing 1: cancel 1r1, cancel report 1r1, compare r1",
                "answering NothingFound: cancel 1r1, cancel report 1r1, answer r1",
            ]
        );
        assert_eq!([in_time.reports().len(), late.reports().len()], [1, 0]);
    }

    #[test]
    fn a_question_is_answered_by_its_reports_as_soon_as_they_are_all_in() {
        let inquiries = ["Grey sofa", "Blue sofa"]
            .map(|about| NewInquiry::new(about, &["What breaks?".to_owned()]));
        let goal = Goal::new("Which sofa lasts", &[], &inquiries, Vec::new(), "").unwrap();
        let plain = sofa_errand(1, &["grey sofa"]);
        let errand = Errand::new(plain.id(), plain.person(), goal, plain.started_at());

        let (errand, _) = errand.started().into_parts();
        let orders =
            [0, 1].map(|nth: usize| errand.id().report_order(&errand.goal().inquiries()[nth]));
        let reported = |order: OrderId, about: &str| Fact::Reported {
            order,
            report: Report::new(about, Vec::new()),
        };

        let asked = told(errand, &orders.map(|order| (1, asked(order, &["library"]))));
        // a log read again tells of the same report twice
        let one = told(
            asked.clone(),
            &[
                (9, reported(orders[0], "A sofa")),
                (9, reported(orders[0], "A sofa")),
                (9, done(orders[0], "library")),
            ],
        );
        let both = told(
            one.clone(),
            &[
                (12, reported(orders[1], "A sofa")),
                (12, reported(orders[1], "The sofa of a forum")),
                (12, done(orders[1], "library")),
            ],
        );
        let one_in_time = told(one.clone(), &[(40, Fact::TimePassed)]);
        let neither = told(asked, &[(40, Fact::TimePassed)]);

        assert_eq!(
            [&one, &both, &one_in_time, &neither].map(words),
            [
                "searching until 40 s",
                "answering Told: cancel report 1r1, cancel report 2r1, answer r1",
                "answering Told: cancel report 1r1, cancel report 2r1, answer r1",
                "searching until 180 s",
            ]
        );
        assert_eq!(
            both.reports().iter().map(|report| report.about()).collect::<Vec<_>>(),
            ["A sofa", "A sofa", "The sofa of a forum"]
        );
    }

    #[test]
    fn a_broker_that_cant_be_asked_or_a_model_that_cant_choose_ends_in_saying_so() {
        let (errand, _) = sofa_errand(1, &["grey sofa"]).started().into_parts();
        let grey = order(&errand, 1);
        let unasked = told(errand.clone(), &[(36, Fact::Failed(Work::Ask(grey)))]);
        let unchosen = told(
            errand,
            &[
                (1, asked(grey, &["big-shop"])),
                (2, found(grey, "big-shop", "100")),
                (3, done(grey, "big-shop")),
                (60, Fact::Failed(Work::Compare { revision: 1 })),
            ],
        );

        assert_eq!(
            [&unasked, &unchosen].map(words),
            [
                "answering Failed: answer r1",
                "answering Failed: cancel 1r1, answer r1",
            ]
        );
    }

    #[test]
    fn a_turn_taken_again_names_its_errands_as_before_and_no_other_turn_does() {
        let bot = TelegramId::new(1);
        let john = TelegramId::new(100);
        let turn = TurnId::new(bot, john, MessageNumber::new(8));

        let names = [
            turn.errand(1),
            turn.errand(2),
            TurnId::new(bot, john, MessageNumber::new(9)).errand(1),
            TurnId::new(bot, TelegramId::new(200), MessageNumber::new(8)).errand(1),
            TurnId::new(TelegramId::new(2), john, MessageNumber::new(8)).errand(1),
        ];
        let distinct = names.iter().collect::<std::collections::HashSet<_>>();

        assert_eq!(
            TurnId::new(bot, john, MessageNumber::new(8)).errand(1),
            names[0]
        );
        assert_eq!(distinct.len(), names.len());
    }
}
