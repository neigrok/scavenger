// a finder's answer to an order, as its domain decides it: a yes carries the query the finder looks for on
// the order, and either says why in words the seeker reads
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer<Q> {
    Yes { query: Q, reason: String },
    No { reason: String },
}

impl<Q> Answer<Q> {
    pub fn reason(&self) -> &str {
        match self {
            Answer::Yes { reason, .. } => reason,
            Answer::No { reason } => reason,
        }
    }

    pub fn query(&self) -> Option<&Q> {
        match self {
            Answer::Yes { query, .. } => Some(query),
            Answer::No { .. } => None,
        }
    }
}
