use time::OffsetDateTime;

use crate::candidate::{CandidateNumber, Find, FindingPlace, Mark};
use crate::picks::{Glance, Picks};
use crate::report::Report;
use crate::research::Conclusion;
use crate::search::{CounterpartyId, OrderId};
use crate::showing::Showing;
use crate::step::Work;

// something that happened, which an errand is told: it can't be refused, only be of no matter by now
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fact {
    // from its person
    Stopped,
    // to go on looking after its answer until then, and be told only of what beats its picks
    Watched {
        until: OffsetDateTime,
    },
    Unwatched,
    Marked {
        candidate: CandidateNumber,
        mark: Mark,
    },

    // from the broker's log
    SourceLooking {
        order: OrderId,
        counterparty: CounterpartyId,
    },
    SourceRefused {
        order: OrderId,
        counterparty: CounterpartyId,
        reason: String,
    },
    SourceDone {
        order: OrderId,
        counterparty: CounterpartyId,
    },
    SourceFailing {
        order: OrderId,
        counterparty: CounterpartyId,
        reason: String,
    },
    Found(Find),
    Reported {
        order: OrderId,
        report: Report,
    },
    // a counterparty told the market an order asked for: the finding at this place holds it
    MarketTold {
        counterparty: CounterpartyId,
        title: String,
        place: FindingPlace,
        told_at: OffsetDateTime,
    },
    // the counterparty that took a research order concluded it
    Researched {
        order: OrderId,
        conclusion: Conclusion,
    },
    OrderEnded(OrderId),

    // from the clock
    TimePassed,

    // from the workers: what a step brought
    Asked {
        order: OrderId,
        counterparties: Vec<(CounterpartyId, String)>,
    },
    Sifted {
        revision: u32,
        round: u32,
        glances: Vec<Glance>,
    },
    Compared {
        revision: u32,
        round: u32,
        picks: Picks,
    },
    // in messages of its own, each with what it shows
    Answered {
        revision: u32,
        round: u32,
        showings: Vec<Showing>,
    },
    Cancelled(OrderId),
    // the market it was to ask for was told lately, so it is read as it is
    MarketKnown(OrderId),
    // the step for this was tried as often as it makes sense
    Failed(Work),
}
