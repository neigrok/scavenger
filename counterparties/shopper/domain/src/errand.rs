use std::cmp::Reverse;
use std::fmt;

use time::{Duration, OffsetDateTime};
use uuid::{Uuid, uuid};

use crate::batch::{Batch, Outcome, Write};
use crate::candidate::{Candidate, CandidateNumber, Find, Mark};
use crate::fact::Fact;
use crate::goal::{Goal, GoalChange, GoalError, Inquiry, Want};
use crate::market::{Market, NamedSegment, Segment, SegmentId};
use crate::message::MessageId;
use crate::people::TelegramId;
use crate::picks::{Ending, Glance, PassedOver, Pick, Picks, Shortlist};
use crate::report::Report;
use crate::research::{Research, Researched};
use crate::search::{OrderId, Search, SearchState, Sought, SourceState};
use crate::step::{Step, Work};
use crate::watch::{Round, Watch};

// the namespace the shopper's turns are named in
const TURNS: Uuid = uuid!("6f927864-1f04-4c93-9f83-3b2c260a2804");

// one turn of the agent, named by the first message it answers: cut off and taken again, it is the same turn
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TurnId(Uuid);

impl TurnId {
    pub fn new(first: MessageId) -> Self {
        let name = format!(
            "{}/{}/{}",
            first.bot(),
            first.person(),
            first.number().value()
        );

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

    // the order that looks for a want as it stands, for as long as a watch lasts
    pub fn watch_order(self, want: &Want, watch: u32) -> OrderId {
        let name = format!(
            "watch/{watch}/{}/{}",
            want.number().value(),
            want.revision()
        );

        OrderId::new(Uuid::new_v5(&self.0, name.as_bytes()))
    }

    // the order that asks for a report on an inquiry
    pub fn report_order(self, inquiry: &Inquiry) -> OrderId {
        let name = format!("report/{}/{}", inquiry.number().value(), inquiry.revision());

        OrderId::new(Uuid::new_v5(&self.0, name.as_bytes()))
    }

    // the order that asks for a segment's market
    pub fn market_order(self, segment: SegmentId) -> OrderId {
        let name = format!("market/{}", segment.uuid());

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
    // finding out what to look for: the round reads what the ones before it brought, and asks for more or concludes
    Researching(u32),
    // what a round of research asked for is looked up; whatever came by then is read at wakes_at
    LookingUp {
        round: u32,
        wakes_at: OffsetDateTime,
    },
    // its wants and inquiries are looked for; whatever came by then is looked at again at wakes_at
    Searching {
        wakes_at: OffsetDateTime,
    },
    Sifting(Round),
    Comparing(Round, Shortlist),
    Answering(Round, Ending),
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

// one thing a person is after, from its start to its answer, and on while it is watched: it is told a fact at a time,
// and says what it needs next
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Errand {
    id: ErrandId,
    person: TelegramId,
    goal: Goal,
    // how it finds out what to look for, when its person said what matters and named no thing
    research: Option<Research>,
    stage: Stage,
    // one for each revision of each want and of each inquiry, and for each watch; those of no matter by now among them
    searches: Vec<Search>,
    // all it was ever brought, numbered as they came
    candidates: Vec<Candidate>,
    // the latest of its watches, on or ended
    watch: Option<Watch>,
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
    // how long a market is waited for, once there is something to choose from: its prices are read against it
    const MARKET_PATIENCE: Duration = Duration::seconds(90);
    // how long its own orders stay open at the broker if nothing cancels them: the errand is over long before
    const ASKED_FOR: Duration = Duration::minutes(15);

    pub fn new(id: ErrandId, person: TelegramId, goal: Goal, started_at: OffsetDateTime) -> Self {
        let (research, stage) = match goal.brief().is_empty() {
            true => (
                None,
                Stage::Searching {
                    wakes_at: started_at,
                },
            ),
            false => (Some(Research::new()), Stage::Researching(1)),
        };

        Self {
            id,
            person,
            goal,
            research,
            stage,
            searches: Vec::new(),
            candidates: Vec::new(),
            watch: None,
            started_at,
            version: 1,
        }
    }

    // an errand as it was kept
    pub fn restored(
        self,
        research: Option<Research>,
        stage: Stage,
        searches: Vec<Search>,
        candidates: Vec<Candidate>,
        watch: Option<Watch>,
        version: u32,
    ) -> Self {
        Self {
            research,
            stage,
            searches,
            candidates,
            watch,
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

    // takes a fact: one about an older goal or round, or an order it doesn't know, changes nothing
    pub fn told(self, fact: &Fact, now: OffsetDateTime) -> Outcome {
        let before = self.clone();
        let revision = self.goal.revision();
        let is_underway =
            |of: u32, round: &Round, number: u32| of == revision && round.number() == number;

        let told = match fact {
            Fact::Stopped => match self.stage {
                Stage::Researching(_)
                | Stage::LookingUp { .. }
                | Stage::Searching { .. }
                | Stage::Sifting(Round::First)
                | Stage::Comparing(Round::First, _)
                | Stage::Answering(Round::First, _) => self.unwatched(now).at(Stage::Stopped),
                // what it was answered with stays: only its watch stops
                Stage::Sifting(Round::News { .. })
                | Stage::Comparing(Round::News { .. }, _)
                | Stage::Answering(Round::News { .. }, _)
                | Stage::Answered(_)
                | Stage::Stopped => self.unwatched(now),
            },
            Fact::Watched { until } => self.watched(*until, now),
            Fact::Unwatched => self.unwatched(now),
            Fact::Marked { candidate, mark } => {
                self.with_candidate(*candidate, |marked| marked.marked(*mark))
            }

            Fact::SourceLooking {
                order,
                counterparty,
            } => self.with_search(*order, |search| {
                search.heard_from(counterparty, SourceState::Looking)
            }),
            Fact::SourceRefused {
                order,
                counterparty,
                reason,
            } => self.with_search(*order, |search| {
                let reason = reason.clone();
                search.heard_from(counterparty, SourceState::NotForThis { reason })
            }),
            Fact::SourceDone {
                order,
                counterparty,
            } => self.with_search(*order, |search| {
                search.heard_from(counterparty, SourceState::Done)
            }),
            Fact::SourceFailing {
                order,
                counterparty,
                reason,
            } => self.with_search(*order, |search| {
                let reason = reason.clone();
                search.heard_from(counterparty, SourceState::Failing { reason })
            }),
            // it chooses among what it had when it began to, by the reports it had
            Fact::Reported { .. } if !self.is_looking() => self,
            Fact::Reported { order, report } => {
                self.with_search(*order, |search| search.reported(report))
            }
            Fact::Found(find) => self.found(find, now),
            Fact::MarketTold {
                counterparty,
                place,
                ..
            } => self.with_search(place.order(), |search| search.brought_by(counterparty)),
            Fact::MarketKnown(order) => self.with_search(*order, Search::closed),
            Fact::OrderEnded(order)
            | Fact::Cancelled(order)
            | Fact::Failed(Work::Cancel(order)) => self.with_search(*order, Search::closed),

            Fact::TimePassed => self,

            Fact::Asked {
                order,
                counterparties,
            } => self.with_search(*order, |search| search.asked(counterparties)),
            Fact::Failed(Work::Ask(order)) => self.with_search(*order, Search::failed),
            Fact::Researched {
                revision: researched,
                round: number,
                researched: research,
            } => match self.stage {
                Stage::Researching(round) if *researched == revision && round == *number => {
                    self.researched(round, research, now)
                }
                Stage::Researching(_)
                | Stage::LookingUp { .. }
                | Stage::Searching { .. }
                | Stage::Sifting(_)
                | Stage::Comparing(..)
                | Stage::Answering(..)
                | Stage::Answered(_)
                | Stage::Stopped => self,
            },
            // what can't be found out leaves nothing to look for
            Fact::Failed(Work::Research {
                revision: failed,
                round: number,
            }) => match self.stage {
                Stage::Researching(round) if *failed == revision && round == *number => {
                    self.at(Stage::Answering(Round::First, Ending::Failed))
                }
                Stage::Researching(_)
                | Stage::LookingUp { .. }
                | Stage::Searching { .. }
                | Stage::Sifting(_)
                | Stage::Comparing(..)
                | Stage::Answering(..)
                | Stage::Answered(_)
                | Stage::Stopped => self,
            },
            Fact::Sifted {
                revision: sifted,
                round: number,
                glances,
            } => match &self.stage {
                Stage::Sifting(round) if is_underway(*sifted, round, *number) => {
                    let next = self.sifted(round, glances);
                    self.at(next)
                }
                Stage::Researching(_)
                | Stage::LookingUp { .. }
                | Stage::Searching { .. }
                | Stage::Sifting(_)
                | Stage::Comparing(..)
                | Stage::Answering(..)
                | Stage::Answered(_)
                | Stage::Stopped => self,
            },
            Fact::Compared {
                revision: compared,
                round: number,
                picks,
            } => match &self.stage {
                Stage::Comparing(round, shortlist) if is_underway(*compared, round, *number) => {
                    let next = Self::compared(round, shortlist, picks);
                    self.at(next)
                }
                Stage::Researching(_)
                | Stage::LookingUp { .. }
                | Stage::Searching { .. }
                | Stage::Sifting(_)
                | Stage::Comparing(..)
                | Stage::Answering(..)
                | Stage::Answered(_)
                | Stage::Stopped => self,
            },
            // a round of a watch that couldn't be done leaves its person with what they had, and nothing to read
            Fact::Failed(
                Work::Sift {
                    revision: failed,
                    round: number,
                }
                | Work::Compare {
                    revision: failed,
                    round: number,
                },
            ) => match &self.stage {
                Stage::Sifting(round) | Stage::Comparing(round, _)
                    if is_underway(*failed, round, *number) =>
                {
                    let next = match round {
                        Round::First => Stage::Answering(Round::First, Ending::Failed),
                        Round::News { before, .. } => Stage::Answered(before.clone()),
                    };
                    self.at(next)
                }
                Stage::Researching(_)
                | Stage::LookingUp { .. }
                | Stage::Searching { .. }
                | Stage::Sifting(_)
                | Stage::Comparing(..)
                | Stage::Answering(..)
                | Stage::Answered(_)
                | Stage::Stopped => self,
            },
            // an answer its chat refuses for good is as good as given: there is no one to give it to
            Fact::Answered {
                revision: answered,
                round: number,
                ..
            }
            | Fact::Failed(Work::Answer {
                revision: answered,
                round: number,
            }) => match &self.stage {
                Stage::Answering(round, ending) if is_underway(*answered, round, *number) => {
                    let told_of = ending.picks().map_or(0, |picks| round.newcomers(picks).len());
                    let watch = self.watch.clone().map(|watch| watch.told_of(told_of));
                    let ending = ending.clone();

                    Self { watch, ..self }.at(Stage::Answered(ending))
                }
                Stage::Researching(_)
                | Stage::LookingUp { .. }
                | Stage::Searching { .. }
                | Stage::Sifting(_)
                | Stage::Comparing(..)
                | Stage::Answering(..)
                | Stage::Answered(_)
                | Stage::Stopped => self,
            },
        };

        let (errand, mut batch) =
            told.settled(now).kept_watching(now).since(&before, now).into_parts();
        if let Fact::Answered { showing, .. } = fact {
            batch.write(Write::Showing(showing.clone()));
        }
        // a market is kept for every errand that names its segment, whatever this one is at by now
        if let Fact::MarketTold {
            counterparty,
            title,
            place,
            told_at,
        } = fact
            && let Some(search) =
                errand.searches.iter().find(|search| search.order() == place.order())
            && let Sought::Market(segment) = search.sought()
        {
            let market = Market::new(*segment, counterparty.clone(), title, *place, *told_at);
            batch.write(Write::Market(market));
        }

        Outcome::new(errand, batch)
    }

    // what is missing now, worked out from what it knows and from nothing else
    pub fn needs(&self) -> Vec<Work> {
        let revision = self.goal.revision();
        let next = match &self.stage {
            Stage::Researching(round) => Some(Work::Research {
                revision,
                round: *round,
            }),
            Stage::LookingUp { .. }
            | Stage::Searching { .. }
            | Stage::Answered(_)
            | Stage::Stopped => None,
            Stage::Sifting(round) => Some(Work::Sift {
                revision,
                round: round.number(),
            }),
            Stage::Comparing(round, _) => Some(Work::Compare {
                revision,
                round: round.number(),
            }),
            Stage::Answering(round, _) => Some(Work::Answer {
                revision,
                round: round.number(),
            }),
        };

        // once it chooses, nothing more is looked for, but what its watch goes on looking for
        let orders = self.searches.iter().filter_map(|search| {
            let is_wanted = self.is_current(search) && self.keeps_open(search);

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

    // a search for a want, an inquiry or a segment as it stands now, its watches' among them
    pub fn is_current(&self, search: &Search) -> bool {
        match search.sought() {
            Sought::Things(_) => self.goal.wants().iter().any(|want| search.looks_for(want)),
            Sought::Report { .. } => {
                let mut inquiries = self.goal.inquiries().iter();
                inquiries.any(|inquiry| search.reports_on(inquiry))
            }
            Sought::Market(segment) => self.segments().iter().any(|named| named.id() == *segment),
        }
    }

    // how the things of a segment it reads are called: by the wants that name it, or as its research asked for it
    pub fn segment_names(&self, segment: SegmentId) -> Vec<&str> {
        let wants = self.goal.wants().iter();
        let wants = wants.filter(|want| want.segment().map(Segment::id) == Some(segment));
        let researched = self.research.iter().flat_map(Research::markets);
        let researched = researched.filter(|market| market.segment().id() == segment);

        let mut names = Vec::new();
        for name in wants.map(Want::name).chain(researched.map(NamedSegment::name)) {
            if !names.contains(&name) {
                names.push(name);
            }
        }

        names
    }

    // the segments whose markets it reads: its wants' and its research's, each once
    pub fn segments(&self) -> Vec<&Segment> {
        let mut segments = self.goal.segments();
        let researched = self.research.iter().flat_map(Research::markets);

        for market in researched.map(|market| market.segment()) {
            if !segments.contains(&market) {
                segments.push(market);
            }
        }

        segments
    }

    // its own search is open while it looks, and a watch's until the watch is over. A market is let finish unless it is
    // stopped, since what it tells is kept for every errand
    fn keeps_open(&self, search: &Search) -> bool {
        match (search.sought(), search.watch()) {
            (Sought::Market(_), _) => self.stage != Stage::Stopped,
            (Sought::Things(_) | Sought::Report { .. }, None) => self.is_looking(),
            (Sought::Things(_) | Sought::Report { .. }, Some(number)) => {
                self.watch.as_ref().is_some_and(|watch| watch.is_on() && watch.number() == number)
            }
        }
    }

    // the latest search for a want as it stands
    pub fn search_for(&self, want: &Want) -> Option<&Search> {
        self.searches.iter().rev().find(|search| search.looks_for(want))
    }

    // until when its order at the broker is to stay open
    pub fn open_until(&self, search: &Search) -> OffsetDateTime {
        let watch = self.watch.as_ref().filter(|watch| Some(watch.number()) == search.watch());

        match watch {
            Some(watch) => watch.until(),
            None => search.placed_at() + Self::ASKED_FOR,
        }
    }

    // what came of its inquiries so far, in their order
    pub fn reports(&self) -> Vec<&Report> {
        let current = self.searches.iter().filter(|search| self.is_current(search));

        current.flat_map(Search::reports).collect()
    }

    // the wants a candidate was found for, as they stand now
    pub fn wants_met(&self, candidate: &Candidate) -> Vec<&Want> {
        let is_found_for = |want: &Want| {
            let mut searches = self.searches.iter().filter(|search| search.looks_for(want));
            searches.any(|search| candidate.orders().contains(&search.order()))
        };

        self.goal.wants().iter().filter(|want| is_found_for(want)).collect()
    }

    // what there is to choose from: found for a want as it stands, and not turned down by its person
    pub fn choices(&self) -> Vec<&Candidate> {
        self.candidates
            .iter()
            .filter(|candidate| candidate.mark() != Some(Mark::Disliked))
            .filter(|candidate| !self.wants_met(candidate).is_empty())
            .collect()
    }

    // what the sift reads: everything there is to choose from, or in a round of its watch the news, beside the picks it
    // has to beat
    pub fn to_sift(&self) -> Vec<&Candidate> {
        let Stage::Sifting(Round::News { news, .. }) = &self.stage else {
            return self.choices();
        };
        let picks = self.ending().and_then(Ending::picks).map(Picks::picks).unwrap_or_default();
        let picked = picks.iter().map(Pick::candidate).collect::<Vec<_>>();

        let choices = self.choices().into_iter();
        choices
            .filter(|choice| picked.contains(&choice.number()) || news.contains(&choice.number()))
            .collect()
    }

    pub fn candidate(&self, number: CandidateNumber) -> Option<&Candidate> {
        self.candidates.iter().find(|candidate| candidate.number() == number)
    }

    // what its person was answered with last: the picks they have while a round of its watch looks at the news
    pub fn ending(&self) -> Option<&Ending> {
        match &self.stage {
            Stage::Answered(ending)
            | Stage::Sifting(Round::News { before: ending, .. })
            | Stage::Comparing(Round::News { before: ending, .. }, _)
            | Stage::Answering(Round::News { before: ending, .. }, _) => Some(ending),
            Stage::Researching(_)
            | Stage::LookingUp { .. }
            | Stage::Searching { .. }
            | Stage::Sifting(Round::First)
            | Stage::Comparing(Round::First, _)
            | Stage::Answering(Round::First, _)
            | Stage::Stopped => None,
        }
    }

    // it still has something to do for its person before they are answered
    pub fn is_open(&self) -> bool {
        match self.stage {
            Stage::Researching(_)
            | Stage::LookingUp { .. }
            | Stage::Searching { .. }
            | Stage::Sifting(Round::First)
            | Stage::Comparing(Round::First, _)
            | Stage::Answering(Round::First, _) => true,
            Stage::Sifting(Round::News { .. })
            | Stage::Comparing(Round::News { .. }, _)
            | Stage::Answering(Round::News { .. }, _)
            | Stage::Answered(_)
            | Stage::Stopped => false,
        }
    }

    // it goes on looking for its person
    pub fn is_watched(&self) -> bool {
        self.watch.as_ref().is_some_and(Watch::is_on)
    }

    // there is something to look out for: a question has nothing to buy, while research finds what to look for
    pub fn can_be_watched(&self) -> bool {
        self.stage != Stage::Stopped && !self.goal.is_question()
    }

    // it finds out what to look for
    pub fn is_researching(&self) -> bool {
        match self.stage {
            Stage::Researching(_) | Stage::LookingUp { .. } => true,
            Stage::Searching { .. }
            | Stage::Sifting(_)
            | Stage::Comparing(..)
            | Stage::Answering(..)
            | Stage::Answered(_)
            | Stage::Stopped => false,
        }
    }

    // it takes in what is brought, until it chooses
    fn is_looking(&self) -> bool {
        match self.stage {
            Stage::Researching(_) | Stage::LookingUp { .. } | Stage::Searching { .. } => true,
            Stage::Sifting(_)
            | Stage::Comparing(..)
            | Stage::Answering(..)
            | Stage::Answered(_)
            | Stage::Stopped => false,
        }
    }

    // when time alone may change what it needs; the day of a watch waits for a search to be over, minutes at most
    pub fn wakes_at(&self) -> Option<OffsetDateTime> {
        let is_answered = matches!(self.stage, Stage::Answered(_));
        let watch = self.watch.as_ref().and_then(|watch| watch.wakes_at(is_answered));

        match &self.stage {
            Stage::LookingUp { wakes_at, .. } | Stage::Searching { wakes_at } => Some(*wakes_at),
            Stage::Stopped => None,
            Stage::Researching(_)
            | Stage::Sifting(_)
            | Stage::Comparing(..)
            | Stage::Answering(..)
            | Stage::Answered(_) => watch,
        }
    }

    // each want, inquiry and market that wasn't looked for as it stands gets a search, and what is there already counts
    // at once; a want looked for while it is watched is looked for as long as the watch lasts. What its watch had
    // gathered is chosen from with all the rest. Research goes on: what its round asks for is read by the next
    fn looked_for(self, now: OffsetDateTime) -> Self {
        let watching = self.watch.as_ref().filter(|watch| watch.is_on()).map(Watch::number);

        let wants = self.goal.wants().iter().map(|want| {
            let things = Sought::Things(want.number());
            match watching {
                Some(watch) => Search::new(
                    self.id.watch_order(want, watch),
                    things,
                    want.revision(),
                    now,
                )
                .for_watch(watch),
                None => Search::new(self.id.order(want), things, want.revision(), now),
            }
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
        let markets = self.segments().into_iter().map(|segment| {
            let segment = segment.id();
            let order = self.id.market_order(segment);

            Search::new(order, Sought::Market(segment), self.goal.revision(), now)
        });
        let wanted = wants.chain(inquiries).chain(markets).collect::<Vec<_>>();

        let mut searches = self.searches;
        for new in wanted {
            let is_looked_for = |search: &Search| match new.sought() {
                Sought::Things(want) => {
                    let want = self.goal.wants().iter().find(|stands| stands.number() == *want);
                    want.is_some_and(|want| search.looks_for(want))
                }
                Sought::Report { .. } | Sought::Market(_) => search.order() == new.order(),
            };

            if !searches.iter().any(is_looked_for) {
                searches.push(new);
            }
        }

        let stage = match self.stage {
            Stage::Researching(round) => Stage::Researching(round),
            Stage::LookingUp { round, .. } => Stage::LookingUp {
                round,
                wakes_at: now,
            },
            Stage::Searching { .. }
            | Stage::Sifting(_)
            | Stage::Comparing(..)
            | Stage::Answering(..)
            | Stage::Answered(_)
            | Stage::Stopped => Stage::Searching { wakes_at: now },
        };
        let watch = self.watch.map(Watch::without_news);
        let searching = Self {
            stage,
            searches,
            watch,
            ..self
        };

        searching.settled(now)
    }

    // watched until then from now, or for longer if it is already; each want as it stands is looked for in an order of
    // the watch's own
    fn watched(self, until: OffsetDateTime, now: OffsetDateTime) -> Self {
        if !self.can_be_watched() {
            return self;
        }

        // an order can't be made to last longer, so a watch made longer asks anew
        let watch = match self.watch {
            Some(watch) if watch.is_on() && until <= watch.until() => {
                return Self {
                    watch: Some(watch),
                    ..self
                };
            }
            Some(watch) if watch.is_on() => watch.renewed(until),
            Some(watch) => watch.again(now, until),
            None => Watch::new(now, until),
        };
        let number = watch.number();

        let mut searches = self.searches;
        for want in self.goal.wants() {
            let order = self.id.watch_order(want, number);

            if searches.iter().all(|search| search.order() != order) {
                let things = Sought::Things(want.number());
                searches.push(Search::new(order, things, want.revision(), now).for_watch(number));
            }
        }

        Self {
            watch: Some(watch),
            searches,
            ..self
        }
    }

    // a round of its watch underway is let go, and its person keeps what they have
    fn unwatched(self, now: OffsetDateTime) -> Self {
        let Some(watch) = self.watch.clone().filter(Watch::is_on) else {
            return self;
        };

        let unwatched = Self {
            watch: Some(watch.ended(now)),
            ..self
        };
        match &unwatched.stage {
            Stage::Sifting(Round::News { before, .. })
            | Stage::Comparing(Round::News { before, .. }, _)
            | Stage::Answering(Round::News { before, .. }, _) => {
                let before = before.clone();
                unwatched.at(Stage::Answered(before))
            }
            Stage::Researching(_)
            | Stage::LookingUp { .. }
            | Stage::Searching { .. }
            | Stage::Sifting(Round::First)
            | Stage::Comparing(Round::First, _)
            | Stage::Answering(Round::First, _)
            | Stage::Answered(_)
            | Stage::Stopped => unwatched,
        }
    }

    // what is found while it searches is one more thing to choose from. Once it chooses, what its watch brings is news,
    // as is what it knew if it comes back changed, its price say, unless it is a pick already; what comes when nothing
    // watches is of no matter
    fn found(self, find: &Find, now: OffsetDateTime) -> Self {
        let order = find.place().order();
        let is_looking = self.is_looking();
        if !is_looking && !self.is_watched() {
            return self;
        }

        let told = self.with_search(order, |search| search.brought_by(find.counterparty()));
        let known = told.candidates.iter().find(|known| known.find().item() == find.item());
        let known = known.map(|known| (known.number(), known.find().title() != find.title()));

        let (told, number, is_news) = match known {
            Some((number, is_changed)) => {
                let picks = told.ending().and_then(Ending::picks).map(Picks::picks);
                let is_picked =
                    picks.unwrap_or_default().iter().any(|pick| pick.candidate() == number);

                let told = told.with_candidate(number, |known| known.found_again(find));
                (told, number, is_changed && !is_picked)
            }
            None => {
                let mut candidates = told.candidates;
                let number = CandidateNumber::new(candidates.len() as u32 + 1);
                candidates.push(Candidate::new(number, find.clone()));

                (Self { candidates, ..told }, number, true)
            }
        };

        let is_choice = told.choices().iter().any(|choice| choice.number() == number);
        if is_looking || !is_news || !is_choice {
            return told;
        }

        let watch = told.watch.clone().map(|watch| watch.with_news(number, now));
        Self { watch, ..told }
    }

    // whether what it looks for is all in, or was waited for long enough
    fn settled(self, now: OffsetDateTime) -> Self {
        match self.stage {
            Stage::LookingUp { round, .. } => self.looked_up(round, now),
            Stage::Searching { .. } => self.searched(now),
            Stage::Researching(_)
            | Stage::Sifting(_)
            | Stage::Comparing(..)
            | Stage::Answering(..)
            | Stage::Answered(_)
            | Stage::Stopped => self,
        }
    }

    // what a round of research asked for is read by the next once it is all in, or once it was waited for long enough
    fn looked_up(self, round: u32, now: OffsetDateTime) -> Self {
        let searches = self.searches.iter().filter(|search| self.is_current(search));
        let lookups = searches.filter(|search| match search.sought() {
            Sought::Report { .. } | Sought::Market(_) => true,
            Sought::Things(_) => false,
        });
        let lookups = lookups.collect::<Vec<_>>();

        let placed_at = lookups.iter().map(|search| search.placed_at()).max().unwrap_or(now);
        let is_awaited = lookups.iter().any(|search| search.is_awaited());
        let waited_until = placed_at + Research::PATIENCE;

        if is_awaited && now < waited_until {
            let wakes_at = waited_until;
            return self.at(Stage::LookingUp { round, wakes_at });
        }

        self.at(Stage::Researching(round + 1))
    }

    // whether the search is over: every source is done, or they were waited for long enough, a market's a little longer.
    // One that keeps failing holds up nothing found elsewhere; while there is nothing, what it may yet bring is waited for
    // too, but a market isn't, having nothing to price
    fn searched(self, now: OffsetDateTime) -> Self {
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
            Sought::Market(_) => false,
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
            return self.at(Stage::Answering(Round::First, ending));
        }

        if is_question {
            return self.at(Stage::Answering(Round::First, Ending::Told));
        }

        let markets = searches.iter().filter(|search| matches!(search.sought(), Sought::Market(_)));
        let market_awaited =
            markets.filter(|search| search.is_awaited()).map(|search| search.placed_at());
        if let Some(placed_at) = market_awaited.max()
            && now < placed_at + Self::MARKET_PATIENCE
        {
            let wakes_at = placed_at + Self::MARKET_PATIENCE;
            return self.at(Stage::Searching { wakes_at });
        }

        if choices.len() <= Shortlist::MOST {
            let shortlist = Shortlist::new(choices, Vec::new());
            return self.at(Stage::Comparing(Round::First, shortlist));
        }

        self.at(Stage::Sifting(Round::First))
    }

    // a watch past its day is over; the news it gathered is looked at once it has waited long enough, while its person
    // has an answer to weigh it against
    fn kept_watching(self, now: OffsetDateTime) -> Self {
        let Some(watch) = self.watch.clone().filter(Watch::is_on) else {
            return self;
        };

        let until = watch.until();
        if now >= until {
            return Self {
                watch: Some(watch.ended(until)),
                ..self
            };
        }

        let Stage::Answered(ending) = &self.stage else {
            return self;
        };
        if !watch.is_round_due(now) {
            return self;
        }

        let (watch, round) = watch.round(ending.clone());
        Self {
            watch: Some(watch),
            ..self
        }
        .at(Stage::Sifting(round))
    }

    // what a round of research brought: more to look up, which the next round reads, or what to look for, which is then
    // searched for like any want. Neither can leave a goal with nothing in it
    fn researched(self, round: u32, researched: &Researched, now: OffsetDateTime) -> Self {
        let research = self.research.clone().unwrap_or_default();

        let (change, research, stage) = match researched {
            // the last round has only to conclude, and what isn't concluded leaves nothing to look for
            Researched::More(_) if Research::is_last(round) => {
                return self.at(Stage::Answering(Round::First, Ending::Failed));
            }
            Researched::More(lookups) => {
                let change = GoalChange {
                    inquiries_added: lookups.inquiries().to_vec(),
                    ..GoalChange::default()
                };
                let research = research.reading(lookups.markets());

                (
                    change,
                    research,
                    Stage::LookingUp {
                        round,
                        wakes_at: now,
                    },
                )
            }
            Researched::Concluded(conclusion) => {
                let research = research.concluded(conclusion.guide());

                (
                    conclusion.change(),
                    research,
                    Stage::Searching { wakes_at: now },
                )
            }
        };
        let Ok(goal) = self.goal.changed(&change) else {
            unreachable!("research only adds to a goal, which is left with its brief at least");
        };

        Self {
            goal,
            research: Some(research),
            ..self
        }
        .at(stage)
        .looked_for(now)
    }

    // where a sift leads: in the first round to the shortlist of the best of everything; in a round of its watch, to the
    // news that looks as good as the picks it has to beat, or back to them when none does
    fn sifted(&self, round: &Round, glances: &[Glance]) -> Stage {
        let Round::News { news, before, .. } = round else {
            let shortlist = self.shortlist(glances);

            return match shortlist.kept().is_empty() {
                true => {
                    let none = Picks::new("", Vec::new(), Vec::new()).after(&shortlist);
                    Stage::Answering(Round::First, Ending::Picked(none))
                }
                false => Stage::Comparing(Round::First, shortlist),
            };
        };

        // a pick turned down since has nothing to defend
        let choices = self.choices().iter().map(|choice| choice.number()).collect::<Vec<_>>();
        let picked =
            before.picks().map(Picks::picks).unwrap_or_default().iter().map(Pick::candidate);
        let picked = picked.filter(|pick| choices.contains(pick)).collect::<Vec<_>>();
        let fit = |candidate: &CandidateNumber| {
            let glance = glances.iter().find(|glance| glance.candidate() == *candidate);
            glance.map(Glance::fit)
        };

        // with all its places taken, the news has to look as good as the last of them; with some free, to do at all
        let bar = match picked.len() >= Picks::MOST {
            true => picked.iter().filter_map(fit).min(),
            false => None,
        };
        let mut passed = news
            .iter()
            .filter_map(|candidate| Some((*candidate, fit(candidate)?)))
            .filter(|(_, fit)| fit.would_do() && bar.is_none_or(|bar| *fit >= bar))
            .collect::<Vec<_>>();
        passed.sort_by_key(|(_, fit)| Reverse(*fit));

        if passed.is_empty() {
            return Stage::Answered(before.clone());
        }

        let kept = picked.into_iter().chain(passed.into_iter().map(|(candidate, _)| candidate));
        Stage::Comparing(round.clone(), Shortlist::new(kept.collect(), Vec::new()))
    }

    // where a comparison leads: to an answer with the picks; in a round of its watch, only when some news made them
    fn compared(round: &Round, shortlist: &Shortlist, picks: &Picks) -> Stage {
        let Round::News { news, before, .. } = round else {
            let picks = picks.clone().after(shortlist);
            return Stage::Answering(Round::First, Ending::Picked(picks));
        };

        let is_beaten = picks.picks().iter().any(|pick| news.contains(&pick.candidate()));
        if !is_beaten {
            return Stage::Answered(before.clone());
        }

        let picks = match before.picks() {
            Some(before) => picks.clone().after_round(before),
            None => picks.clone(),
        };
        Stage::Answering(round.clone(), Ending::Picked(picks))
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

    pub fn research(&self) -> Option<&Research> {
        self.research.as_ref()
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

    pub fn watch(&self) -> Option<&Watch> {
        self.watch.as_ref()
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
    use crate::goal::{Check, NewInquiry, NewWant, Terms, WantChange, WantNumber, Weight};
    use crate::message::MessageNumber;
    use crate::picks::{Fit, Pick};
    use crate::report::Claim;
    use crate::research::{Conclusion, GuideLine, Lookups};
    use crate::search::CounterpartyId;
    use crate::showing::Showing;

    fn sofa_errand(nth: u32, wants: &[&str]) -> Errand {
        let first = MessageId::new(
            TelegramId::new(1),
            TelegramId::new(100),
            MessageNumber::new(8),
        );
        let turn = TurnId::new(first);
        let wants = wants
            .iter()
            .map(|want| NewWant::new(want, Terms::new(&format!(r#"{{"want":"{want}"}}"#))))
            .collect::<Vec<_>>();
        let goal = Goal::new("A sofa", "", &wants, &[], Vec::new(), "").unwrap();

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

    fn asked(order: OrderId, counterparties: &[&str]) -> Fact {
        let counterparties = counterparties
            .iter()
            .map(|counterparty| (CounterpartyId::new(counterparty), counterparty.to_string()));

        Fact::Asked {
            order,
            counterparties: counterparties.collect(),
        }
    }

    fn found(order: OrderId, counterparty: &str, reference: &str) -> Fact {
        let counterparty = CounterpartyId::new(counterparty);
        let place = FindingPlace::new(order, 1);
        let item = ItemId::found(&counterparty, Some(reference), place);

        Fact::Found(Find::new(
            item,
            counterparty,
            place,
            &format!("Sofa {reference}"),
            None,
        ))
    }

    fn done(order: OrderId, counterparty: &str) -> Fact {
        Fact::SourceDone {
            order,
            counterparty: CounterpartyId::new(counterparty),
        }
    }

    fn failing(order: OrderId, counterparty: &str) -> Fact {
        Fact::SourceFailing {
            order,
            counterparty: CounterpartyId::new(counterparty),
            reason: "Turned away".to_owned(),
        }
    }

    fn answered(errand: &Errand) -> Fact {
        Fact::Answered {
            revision: errand.goal().revision(),
            round: 0,
            showing: Showing::new(
                MessageId::new(TelegramId::new(1), errand.person(), MessageNumber::new(501)),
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

            let watch = search.watch().map(|watch| format!(" watch {watch}")).unwrap_or_default();

            match search.sought() {
                Sought::Things(want) => format!("{}r{revision}{watch}", want.value()),
                Sought::Report { inquiry, .. } => format!("report {}r{revision}", inquiry.value()),
                Sought::Market(_) => "market".to_owned(),
            }
        };
        let in_round = |round: u32| match round {
            0 => String::new(),
            round => format!(" round {round}"),
        };
        let stage = match errand.stage() {
            Stage::Researching(round) => format!("researching round {round}"),
            Stage::LookingUp { round, wakes_at } => format!(
                "looking up round {round} until {} s",
                (*wakes_at - errand.started_at()).whole_seconds()
            ),
            Stage::Searching { wakes_at } => {
                format!(
                    "searching until {} s",
                    (*wakes_at - errand.started_at()).whole_seconds()
                )
            }
            Stage::Sifting(round) => format!("sifting{}", in_round(round.number())),
            Stage::Comparing(round, shortlist) => {
                format!(
                    "comparing {}{}",
                    shortlist.kept().len(),
                    in_round(round.number())
                )
            }
            Stage::Answering(round, Ending::Picked(picks)) => {
                format!(
                    "answering with {}{}",
                    picks.picks().len(),
                    in_round(round.number())
                )
            }
            Stage::Answering(round, ending) => {
                format!("answering {ending:?}{}", in_round(round.number()))
            }
            Stage::Answered(_) => "answered".to_owned(),
            Stage::Stopped => "stopped".to_owned(),
        };
        let needs = errand.needs().into_iter().map(|work| match work {
            Work::Ask(order) => format!("ask {}", name(order)),
            Work::Cancel(order) => format!("cancel {}", name(order)),
            Work::Research { revision, round } => format!("research r{revision} round {round}"),
            Work::Sift { revision, round } => format!("sift r{revision}{}", in_round(round)),
            Work::Compare { revision, round } => format!("compare r{revision}{}", in_round(round)),
            Work::Answer { revision, round } => format!("answer r{revision}{}", in_round(round)),
        });
        let needs = needs.collect::<Vec<_>>();

        match needs.is_empty() {
            true => stage,
            false => format!("{stage}: {}", needs.join(", ")),
        }
    }

    #[test]
    fn an_errand_goes_from_its_orders_to_its_answer_and_frees_the_counterparties_once_it_chooses() {
        let (errand, _) = sofa_errand(1, &["grey sofa"]).started().into_parts();
        let grey = order(&errand, 1);
        let refused = Fact::SourceRefused {
            order: grey,
            counterparty: CounterpartyId::new("car-shop"),
            reason: "I only know cars".to_owned(),
        };
        let found_twelve =
            (1..=12).map(|number| found(grey, "big-shop", &number.to_string())).collect::<Vec<_>>();
        let glance = |number: u32, fit: u8, why: &str| {
            Glance::new(CandidateNumber::new(number), Fit::new(fit), why)
        };
        let sifted = Fact::Sifted {
            revision: 1,
            round: 0,
            glances: vec![
                glance(1, 2, "Too big"),
                glance(3, 6, "Dear"),
                glance(7, 9, "Grey, fits"),
            ],
        };
        let compared = Fact::Compared {
            revision: 1,
            round: 0,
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
        // the log may tell of a counterparty before the step that asked it is finished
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
            round: 0,
            glances: glances.collect(),
        };
        let sifting = told(
            errand,
            &[(3, Fact::OrderEnded(grey)), (3, Fact::OrderEnded(blue))],
        );
        let comparing = told(sifting, &[(9, sifted)]);

        let Stage::Comparing(_, shortlist) = comparing.stage() else {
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
            round: 0,
            picks: Picks::new("Either", Vec::new(), Vec::new()),
        };

        let cheaper = GoalChange {
            changed: vec![WantChange {
                number: WantNumber::new(1),
                name: None,
                terms: Some(Terms::new(r#"{"want":"grey sofa under 500"}"#)),
                segment: None,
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
                (
                    4,
                    Fact::Compared {
                        revision: 1,
                        round: 0,
                        picks,
                    },
                ),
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
    fn a_watched_errand_looks_on_after_its_answer_and_tells_only_of_what_makes_its_picks() {
        let (errand, _) = sofa_errand(1, &["grey sofa"]).started().into_parts();
        let grey = order(&errand, 1);
        let first_picks = Picks::new(
            "Take it",
            vec![Pick::new(CandidateNumber::new(1), "Grey sofa", "It fits")],
            Vec::new(),
        );
        let answered = told(
            errand.clone(),
            &[
                (1, asked(grey, &["big-shop"])),
                (2, found(grey, "big-shop", "1")),
                (2, found(grey, "big-shop", "2")),
                (3, done(grey, "big-shop")),
                (
                    4,
                    Fact::Compared {
                        revision: 1,
                        round: 0,
                        picks: first_picks,
                    },
                ),
                (5, answered(&errand)),
                (6, Fact::Cancelled(grey)),
            ],
        );

        let until = errand.started_at() + Duration::days(30);
        let watched = told(answered.clone(), &[(10, Fact::Watched { until })]);
        let watching = watched.id().watch_order(&watched.goal().wants()[0], 1);
        let cheaper = {
            let counterparty = CounterpartyId::new("big-shop");
            let place = FindingPlace::new(watching, 9);
            let item = ItemId::found(&counterparty, Some("2"), place);
            Fact::Found(Find::new(
                item,
                counterparty,
                place,
                "Sofa 2, now 400 AED",
                None,
            ))
        };
        // the pick and a thing found again as it was are no news; a new thing and a cheaper one are
        let gathering = told(
            watched.clone(),
            &[
                (11, asked(watching, &["big-shop"])),
                (20, found(watching, "big-shop", "1")),
                (20, found(watching, "big-shop", "2")),
                (20, found(watching, "big-shop", "3")),
                (21, cheaper),
            ],
        );
        let waiting = told(gathering.clone(), &[(300, Fact::TimePassed)]);
        let sifting = told(waiting.clone(), &[(320, Fact::TimePassed)]);
        let glance =
            |number: u32, fit: u8| Glance::new(CandidateNumber::new(number), Fit::new(fit), "");
        let comparing = told(
            sifting.clone(),
            &[(
                330,
                Fact::Sifted {
                    revision: 1,
                    round: 1,
                    glances: vec![glance(1, 7), glance(2, 3), glance(3, 8)],
                },
            )],
        );
        let new_picks = Picks::new(
            "Take the new one",
            vec![
                Pick::new(CandidateNumber::new(3), "Grey sofa, new", "Cheaper"),
                Pick::new(CandidateNumber::new(1), "Grey sofa", "It fits"),
            ],
            Vec::new(),
        );
        let telling = told(
            comparing.clone(),
            &[(
                360,
                Fact::Compared {
                    revision: 1,
                    round: 1,
                    picks: new_picks,
                },
            )],
        );
        let told_of = told(
            telling.clone(),
            &[(
                370,
                Fact::Answered {
                    revision: 1,
                    round: 1,
                    showing: Showing::new(
                        MessageId::new(
                            TelegramId::new(1),
                            errand.person(),
                            MessageNumber::new(502),
                        ),
                        errand.id(),
                        vec![CandidateNumber::new(3)],
                    ),
                },
            )],
        );

        // what looks worse than what it has ends its round at the sift
        let worse = told(
            told_of.clone(),
            &[
                (400, found(watching, "big-shop", "4")),
                (700, Fact::TimePassed),
                (
                    710,
                    Fact::Sifted {
                        revision: 1,
                        round: 2,
                        glances: vec![glance(1, 7), glance(3, 8), glance(4, 2)],
                    },
                ),
            ],
        );
        let unwatched = told(worse.clone(), &[(800, Fact::Unwatched)]);

        let to_sift = sifting
            .to_sift()
            .iter()
            .map(|candidate| candidate.number().value())
            .collect::<Vec<_>>();
        let watch = worse.watch().unwrap();
        let Some(Ending::Picked(picks)) = worse.ending() else {
            unreachable!("it was answered with picks");
        };
        assert_eq!(
            [
                &answered, &watched, &gathering, &waiting, &sifting, &comparing, &telling,
                &told_of, &worse, &unwatched
            ]
            .map(words),
            [
                "answered",
                "answered: ask 1r1 watch 1",
                "answered",
                "answered",
                "sifting round 1: sift r1 round 1",
                "comparing 2 round 1: compare r1 round 1",
                "answering with 2 round 1: answer r1 round 1",
                "answered",
                "answered",
                "answered: cancel 1r1 watch 1",
            ]
        );
        assert_eq!(
            gathering.watch().unwrap().news(),
            [CandidateNumber::new(3), CandidateNumber::new(2)]
        );
        assert_eq!(to_sift, [1, 2, 3]);
        assert_eq!([watch.looked_at(), watch.told()], [3, 1]);
        assert_eq!(picks.advice(), "Take the new one");
        assert_eq!(
            gathering.wakes_at(),
            Some(errand.started_at() + Duration::seconds(320))
        );
    }

    #[test]
    fn a_change_under_a_watch_is_looked_for_as_long_as_it_lasts_and_its_day_ends_it() {
        let (errand, _) = sofa_errand(1, &["grey sofa"]).started().into_parts();
        let grey = order(&errand, 1);
        let answered = told(
            errand.clone(),
            &[
                (1, asked(grey, &["big-shop"])),
                (2, found(grey, "big-shop", "1")),
                (3, done(grey, "big-shop")),
                (
                    4,
                    Fact::Compared {
                        revision: 1,
                        round: 0,
                        picks: Picks::new("", Vec::new(), Vec::new()),
                    },
                ),
                (5, answered(&errand)),
                (6, Fact::Cancelled(grey)),
            ],
        );
        let until = errand.started_at() + Duration::days(1);
        let first_watch = errand.id().watch_order(&errand.goal().wants()[0], 1);
        let watched = told(
            answered,
            &[
                (10, Fact::Watched { until }),
                (11, asked(first_watch, &["big-shop"])),
            ],
        );

        let cheaper = GoalChange {
            changed: vec![WantChange {
                number: WantNumber::new(1),
                name: None,
                terms: Some(Terms::new(r#"{"want":"grey sofa under 500"}"#)),
                segment: None,
            }],
            ..GoalChange::default()
        };
        let at = errand.started_at() + Duration::seconds(20);
        let (changed, _) = watched.clone().changed(&cheaper, at).unwrap().into_parts();
        let watching = changed.id().watch_order(&changed.goal().wants()[0], 1);
        let comparing = told(
            changed.clone(),
            &[
                (21, asked(watching, &["big-shop"])),
                (22, found(watching, "big-shop", "1")),
                (23, done(watching, "big-shop")),
            ],
        );
        let ended = told(comparing.clone(), &[(86_400, Fact::TimePassed)]);
        let longer = errand.started_at() + Duration::days(2);
        let renewed = told(comparing.clone(), &[(30, Fact::Watched { until: longer })]);

        assert_eq!(
            [&watched, &changed, &comparing, &ended, &renewed].map(words),
            [
                "answered",
                "searching until 60 s: cancel 1r1 watch 1, ask 1r2 watch 1",
                "comparing 1: cancel 1r1 watch 1, compare r2",
                "comparing 1: cancel 1r1 watch 1, cancel 1r2 watch 1, compare r2",
                "comparing 1: cancel 1r1 watch 1, cancel 1r2 watch 1, ask 1r2 watch 2, compare r2",
            ]
        );
        assert_eq!(comparing.wakes_at(), Some(until));
        assert_eq!(
            comparing.open_until(comparing.search_for(&comparing.goal().wants()[0]).unwrap()),
            until
        );
        assert_eq!(ended.wakes_at(), None);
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
        let goal = Goal::new("A sofa", "", &wants, &[sturdy], Vec::new(), "").unwrap();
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
    fn a_segments_market_is_asked_once_waited_for_a_little_longer_and_kept_whatever_the_errand_is_at()
     {
        let sofas = Segment::new(r#"{"want":"sofa","location":"Dubai"}"#);
        let wants = ["grey sofa", "blue sofa"].map(|want| {
            let terms = Terms::new(&format!(r#"{{"want":"{want}"}}"#));
            NewWant::new(want, terms).with_segment(Some(sofas.clone()))
        });
        let goal = Goal::new("A sofa", "", &wants, &[], Vec::new(), "").unwrap();
        let plain = sofa_errand(1, &["grey sofa"]);
        let errand = Errand::new(plain.id(), plain.person(), goal, plain.started_at());

        let (errand, _) = errand.started().into_parts();
        let grey = order(&errand, 1);
        let blue = order(&errand, 2);
        let market = errand.id().market_order(sofas.id());
        let told_at = errand.started_at() + Duration::seconds(95);
        let told_market = Fact::MarketTold {
            counterparty: CounterpartyId::new("big-shop"),
            title: "Market: sofas in Dubai, 40 listings".to_owned(),
            place: FindingPlace::new(market, 1),
            told_at,
        };

        let found = told(
            errand.clone(),
            &[
                (1, asked(grey, &["big-shop"])),
                (1, asked(blue, &["big-shop"])),
                (1, asked(market, &["big-shop"])),
                (2, found(grey, "big-shop", "100")),
                (3, done(grey, "big-shop")),
                (3, done(blue, "big-shop")),
            ],
        );
        let waited = told(found.clone(), &[(40, Fact::TimePassed)]);
        let in_time = told(waited.clone(), &[(70, done(market, "big-shop"))]);
        let late = told(waited.clone(), &[(90, Fact::TimePassed)]);
        let stopped = told(late.clone(), &[(91, Fact::Stopped)]);
        let known = told(errand.clone(), &[(1, Fact::MarketKnown(market))]);
        let (_, kept) = late.told(&told_market, told_at).into_parts();

        assert_eq!(
            [&errand, &found, &waited, &in_time, &stopped, &known].map(words),
            [
                "searching until 40 s: ask 1r1, ask 2r1, ask market",
                "searching until 40 s",
                "searching until 90 s",
                "comparing 1: cancel 1r1, cancel 2r1, compare r1",
                "stopped: cancel 1r1, cancel 2r1, cancel market",
                "searching until 40 s: ask 1r1, ask 2r1",
            ]
        );
        assert_eq!(
            kept.writes(),
            [Write::Market(Market::new(
                sofas.id(),
                CounterpartyId::new("big-shop"),
                "Market: sofas in Dubai, 40 listings",
                FindingPlace::new(market, 1),
                told_at,
            ))]
        );
    }

    #[test]
    fn a_question_is_answered_by_its_reports_as_soon_as_they_are_all_in() {
        let inquiries = ["Grey sofa", "Blue sofa"]
            .map(|about| NewInquiry::new(about, &["What breaks?".to_owned()]));
        let goal = Goal::new("Which sofa lasts", "", &[], &inquiries, Vec::new(), "").unwrap();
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
                (
                    60,
                    Fact::Failed(Work::Compare {
                        revision: 1,
                        round: 0,
                    }),
                ),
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
        let first = |bot, person, number| {
            TurnId::new(MessageId::new(
                TelegramId::new(bot),
                TelegramId::new(person),
                MessageNumber::new(number),
            ))
        };
        let turn = first(1, 100, 8);

        let names = [
            turn.errand(1),
            turn.errand(2),
            first(1, 100, 9).errand(1),
            first(1, 200, 8).errand(1),
            first(2, 100, 8).errand(1),
        ];
        let distinct = names.iter().collect::<std::collections::HashSet<_>>();

        assert_eq!(first(1, 100, 8).errand(1), names[0]);
        assert_eq!(distinct.len(), names.len());
    }

    #[test]
    fn an_errand_that_names_no_thing_finds_out_in_rounds_what_to_look_for_and_then_looks_for_it() {
        let first = MessageId::new(
            TelegramId::new(1),
            TelegramId::new(100),
            MessageNumber::new(8),
        );
        let goal = Goal::new(
            "A car cheap to own",
            "A used car in Dubai that costs little to own",
            &[],
            &[],
            vec![Check::new("No accident history", Weight::Must)],
            "",
        )
        .unwrap();
        let errand = Errand::new(
            TurnId::new(first).errand(1),
            TelegramId::new(100),
            goal,
            datetime!(2026-01-01 10:00 UTC),
        );
        let (errand, _) = errand.started().into_parts();

        let yaris = Segment::new(r#"{"want":"used Toyota Yaris","location":"Dubai"}"#);
        let questions = ["Which cars cost least to own?".to_owned()];
        let lookups = Lookups::new(
            vec![NewInquiry::new("Cheap cars to own in the UAE", &questions)],
            vec![NamedSegment::new("Toyota Yaris", yaris.clone())],
        );
        let more = Fact::Researched {
            revision: 1,
            round: 1,
            researched: Researched::More(lookups),
        };
        let looking_up = told(errand.clone(), &[(5, more)]);
        let report = looking_up.id().report_order(&looking_up.goal().inquiries()[0]);
        let market = looking_up.id().market_order(yaris.id());
        let asked = told(
            looking_up.clone(),
            &[
                (6, asked(report, &["web"])),
                (6, asked(market, &["dubizzle"])),
                (30, done(report, "web")),
            ],
        );
        let waited = told(asked.clone(), &[(185, Fact::TimePassed)]);

        let claim = Claim::new(
            "The Yaris is the cheapest to run",
            "Owners",
            None,
            "https://a.test/1",
        );
        let yaris_want = NewWant::new(
            "Toyota Yaris",
            Terms::new(r#"{"want":"used Toyota Yaris"}"#),
        )
        .with_segment(Some(yaris.clone()));
        let conclusion = Conclusion::new(
            vec![GuideLine::new(
                "The Yaris costs least to run",
                vec![claim.clone()],
            )],
            vec![yaris_want],
            vec![
                Check::new("No accident history", Weight::Must),
                Check::new("Serviced CVT", Weight::Must),
            ],
            "Cheap to own matters most",
        );
        let concluded = Fact::Researched {
            revision: 2,
            round: 2,
            researched: Researched::Concluded(conclusion),
        };
        let searching = told(waited.clone(), &[(190, concluded)]);
        let research = searching.research().unwrap();

        assert_eq!(
            [&errand, &looking_up, &asked, &waited, &searching].map(words),
            [
                "researching round 1: research r1 round 1",
                "looking up round 1 until 185 s: ask report 1r2, ask market",
                "looking up round 1 until 185 s",
                "researching round 2: research r2 round 2",
                "searching until 230 s: ask 1r3",
            ]
        );
        assert!(errand.can_be_watched());
        assert_eq!(searching.goal().checks().len(), 2);
        assert_eq!(searching.goal().notes(), "Cheap to own matters most");
        assert_eq!(
            research.guide().unwrap(),
            [GuideLine::new("The Yaris costs least to run", vec![claim])]
        );
        assert_eq!(searching.segments(), [&yaris]);
    }

    #[test]
    fn research_that_still_asks_for_more_in_its_last_round_ends_unfinished() {
        let first = MessageId::new(
            TelegramId::new(1),
            TelegramId::new(100),
            MessageNumber::new(8),
        );
        let goal = Goal::new("A sofa", "A sofa for a big dog", &[], &[], Vec::new(), "").unwrap();
        let errand = Errand::new(
            TurnId::new(first).errand(1),
            TelegramId::new(100),
            goal,
            datetime!(2026-01-01 10:00 UTC),
        );
        let (errand, _) = errand.started().into_parts();

        let mut rounds = vec![words(&errand)];
        let mut errand = errand;
        for round in 1..=Research::LAST_ROUND {
            let questions = [format!("Question {round}")];
            let lookups = Lookups::new(vec![NewInquiry::new("Sofas", &questions)], Vec::new());
            let more = Fact::Researched {
                revision: errand.goal().revision(),
                round,
                researched: Researched::More(lookups),
            };
            let seconds = i64::from(round) * 200;

            errand = told(
                errand,
                &[(seconds, more), (seconds + 190, Fact::TimePassed)],
            );
            rounds.push(words(&errand));
        }

        assert_eq!(
            rounds,
            [
                "researching round 1: research r1 round 1",
                "researching round 2: ask report 1r2, research r2 round 2",
                "researching round 3: ask report 1r2, ask report 2r3, research r3 round 3",
                "researching round 4: ask report 1r2, ask report 2r3, ask report 3r4, research r4 round 4",
                "answering Failed: answer r4",
            ]
        );
    }
}
