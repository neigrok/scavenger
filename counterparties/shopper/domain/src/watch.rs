use time::{Duration, OffsetDateTime};

use crate::candidate::CandidateNumber;
use crate::picks::{Ending, Pick, Picks};

// an answered errand going on looking until a day, and what it saw meanwhile: new things are gathered for a while,
// then looked at together in a round, against the picks its person has
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Watch {
    // counts the errand's watches, so that each asks in orders of its own
    number: u32,
    since: OffsetDateTime,
    until: OffsetDateTime,
    // when it was stopped, or its day came
    ended_at: Option<OffsetDateTime>,
    // found since the last round began, to be looked at in the next
    news: Vec<CandidateNumber>,
    news_since: Option<OffsetDateTime>,
    // counts the rounds of all the errand's watches, so that each has steps of its own
    rounds: u32,
    // how many new things it looked at, and how many of those made the picks
    looked_at: u32,
    told: u32,
}

impl Watch {
    // how long a watch lasts unless its person says otherwise
    pub const USUAL: Duration = Duration::days(30);
    // the longest one can be asked for
    pub const LONGEST: Duration = Duration::days(90);
    // how long the first news waits for more: the finds of one look come within a minute or two
    const GATHERING: Duration = Duration::minutes(5);

    pub fn new(since: OffsetDateTime, until: OffsetDateTime) -> Self {
        Self {
            number: 1,
            since,
            until,
            ended_at: None,
            news: Vec::new(),
            news_since: None,
            rounds: 0,
            looked_at: 0,
            told: 0,
        }
    }

    // a watch as it was kept; what it had gathered is given to it again, as it came
    pub fn restored(
        self,
        number: u32,
        ended_at: Option<OffsetDateTime>,
        rounds: u32,
        looked_at: u32,
        told: u32,
    ) -> Self {
        Self {
            number,
            ended_at,
            rounds,
            looked_at,
            told,
            ..self
        }
    }

    // watched again once this one ended: a new watch, which counts anew and numbers its rounds on
    pub fn again(self, since: OffsetDateTime, until: OffsetDateTime) -> Self {
        Self {
            number: self.number + 1,
            rounds: self.rounds,
            ..Self::new(since, until)
        }
    }

    // the same watch, longer: it counts on, and asks in orders of its own, since an order can't be made to last longer
    pub fn renewed(self, until: OffsetDateTime) -> Self {
        Self {
            number: self.number + 1,
            until,
            ..self
        }
    }

    pub fn ended(self, at: OffsetDateTime) -> Self {
        Self {
            ended_at: Some(at),
            news: Vec::new(),
            news_since: None,
            ..self
        }
    }

    // something found that may beat the picks; found twice before its round, it is looked at once
    pub fn with_news(self, candidate: CandidateNumber, now: OffsetDateTime) -> Self {
        let mut news = self.news;
        if !news.contains(&candidate) {
            news.push(candidate);
        }

        Self {
            news,
            news_since: Some(self.news_since.unwrap_or(now)),
            ..self
        }
    }

    // what was gathered is chosen from with everything else, once the goal changes
    pub fn without_news(self) -> Self {
        Self {
            news: Vec::new(),
            news_since: None,
            ..self
        }
    }

    // the news has waited long enough to be looked at
    pub fn is_round_due(&self, now: OffsetDateTime) -> bool {
        self.round_due_at().is_some_and(|due_at| now >= due_at)
    }

    // a round over the news gathered, against what its person was answered with; the news is counted as looked at
    pub fn round(self, before: Ending) -> (Self, Round) {
        let number = self.rounds + 1;
        let round = Round::News {
            number,
            news: self.news.clone(),
            before,
        };

        let watch = Self {
            rounds: number,
            looked_at: self.looked_at + self.news.len() as u32,
            ..self.without_news()
        };

        (watch, round)
    }

    pub fn told_of(self, count: usize) -> Self {
        Self {
            told: self.told + count as u32,
            ..self
        }
    }

    pub fn is_on(&self) -> bool {
        self.ended_at.is_none()
    }

    // when time alone may change it: its day, or a round coming due while its person has an answer
    pub fn wakes_at(&self, is_answered: bool) -> Option<OffsetDateTime> {
        if !self.is_on() {
            return None;
        }

        let round_due_at = self.round_due_at().filter(|_| is_answered);

        Some(round_due_at.map_or(self.until, |due_at| due_at.min(self.until)))
    }

    fn round_due_at(&self) -> Option<OffsetDateTime> {
        self.news_since.map(|since| since + Self::GATHERING)
    }

    pub fn number(&self) -> u32 {
        self.number
    }

    pub fn since(&self) -> OffsetDateTime {
        self.since
    }

    pub fn until(&self) -> OffsetDateTime {
        self.until
    }

    pub fn ended_at(&self) -> Option<OffsetDateTime> {
        self.ended_at
    }

    pub fn news(&self) -> &[CandidateNumber] {
        &self.news
    }

    pub fn news_since(&self) -> Option<OffsetDateTime> {
        self.news_since
    }

    pub fn rounds(&self) -> u32 {
        self.rounds
    }

    pub fn looked_at(&self) -> u32 {
        self.looked_at
    }

    pub fn told(&self) -> u32 {
        self.told
    }
}

// which choosing an errand is in: the first since its goal last changed, over everything there is to choose from; or a
// round of its watch, over the news beside the picks its person has
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Round {
    First,
    News {
        number: u32,
        news: Vec<CandidateNumber>,
        // what its person was answered with when the round began, and still is if nothing beats it
        before: Ending,
    },
}

impl Round {
    // the first is 0, and its steps are named as they were before there were rounds
    pub fn number(&self) -> u32 {
        match self {
            Round::First => 0,
            Round::News { number, .. } => *number,
        }
    }

    pub fn news(&self) -> &[CandidateNumber] {
        match self {
            Round::First => &[],
            Round::News { news, .. } => news,
        }
    }

    // the picks the news has to beat: none in the first round, nor when nothing would do before
    pub fn picks_before(&self) -> Option<&Picks> {
        match self {
            Round::First => None,
            Round::News { before, .. } => before.picks(),
        }
    }

    // the picks it came to that weren't among those its person had
    pub fn newcomers<'a>(&self, picks: &'a Picks) -> Vec<&'a Pick> {
        let Round::News { news, .. } = self else {
            return Vec::new();
        };

        picks.picks().iter().filter(|pick| news.contains(&pick.candidate())).collect()
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    #[test]
    fn news_waits_for_more_while_its_person_has_an_answer_and_never_past_the_watch_s_day() {
        let since = datetime!(2026-01-01 10:00 UTC);
        let watch = Watch::new(since, datetime!(2026-01-31 10:00 UTC));
        let number = CandidateNumber::new;

        let quiet = watch.clone();
        let one = watch.with_news(number(7), datetime!(2026-01-02 9:00 UTC));
        let two = one.clone().with_news(number(8), datetime!(2026-01-02 9:03 UTC));
        let twice = two.clone().with_news(number(7), datetime!(2026-01-02 9:04 UTC));
        let late = Watch::new(since, datetime!(2026-01-02 9:02 UTC))
            .with_news(number(7), datetime!(2026-01-02 9:00 UTC));

        assert_eq!(quiet.wakes_at(true), Some(datetime!(2026-01-31 10:00 UTC)));
        assert_eq!(two.wakes_at(true), Some(datetime!(2026-01-02 9:05 UTC)));
        assert_eq!(two.wakes_at(false), Some(datetime!(2026-01-31 10:00 UTC)));
        assert_eq!(twice.news(), [number(7), number(8)]);
        assert_eq!(late.wakes_at(true), Some(datetime!(2026-01-02 9:02 UTC)));
        assert_eq!(two.clone().ended(since).wakes_at(true), None);
        assert!(!two.is_round_due(datetime!(2026-01-02 9:04 UTC)));
        assert!(two.is_round_due(datetime!(2026-01-02 9:05 UTC)));
    }

    #[test]
    fn a_round_takes_the_news_and_a_watch_begun_again_numbers_its_rounds_on() {
        let since = datetime!(2026-01-01 10:00 UTC);
        let watch = Watch::new(since, datetime!(2026-01-31 10:00 UTC))
            .with_news(CandidateNumber::new(7), since)
            .with_news(CandidateNumber::new(8), since);

        let (watched, round) = watch.round(Ending::NothingFound);
        let again = watched.clone().ended(since).again(
            datetime!(2026-02-01 10:00 UTC),
            datetime!(2026-03-01 10:00 UTC),
        );

        assert_eq!(
            round,
            Round::News {
                number: 1,
                news: vec![CandidateNumber::new(7), CandidateNumber::new(8)],
                before: Ending::NothingFound,
            }
        );
        assert_eq!(watched.news(), []);
        assert_eq!(watched.looked_at(), 2);
        assert_eq!(
            again,
            Watch::new(
                datetime!(2026-02-01 10:00 UTC),
                datetime!(2026-03-01 10:00 UTC)
            )
            .restored(2, None, 1, 0, 0)
        );
    }
}
