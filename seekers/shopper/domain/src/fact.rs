use time::OffsetDateTime;

use crate::candidate::{CandidateNumber, Find, Mark};
use crate::picks::{Glance, Picks};
use crate::report::Report;
use crate::search::{FinderId, OrderId};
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
        finder: FinderId,
    },
    SourceRefused {
        order: OrderId,
        finder: FinderId,
        reason: String,
    },
    SourceDone {
        order: OrderId,
        finder: FinderId,
    },
    SourceFailing {
        order: OrderId,
        finder: FinderId,
        reason: String,
    },
    Found(Find),
    Reported {
        order: OrderId,
        report: Report,
    },
    OrderEnded(OrderId),

    // from the clock
    TimePassed,

    // from the workers: what a step brought
    Asked {
        order: OrderId,
        finders: Vec<(FinderId, String)>,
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
    Answered {
        revision: u32,
        round: u32,
        showing: Showing,
    },
    Cancelled(OrderId),
    // the step for this was tried as often as it makes sense
    Failed(Work),
}
