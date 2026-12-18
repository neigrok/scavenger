// a counterparty's answer to an order, as its domain decides it: a yes carries the query the counterparty looks for on
// the order, and either says why in words the owner reads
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

    // the same answer, its reason cut to this many bytes at most
    pub fn with_reason_within(self, bytes: usize) -> Self {
        let cut = |mut reason: String| {
            reason.truncate(reason.floor_char_boundary(bytes));
            reason
        };

        match self {
            Answer::Yes { query, reason } => Answer::Yes {
                query,
                reason: cut(reason),
            },
            Answer::No { reason } => Answer::No {
                reason: cut(reason),
            },
        }
    }

    pub fn query(&self) -> Option<&Q> {
        match self {
            Answer::Yes { query, .. } => Some(query),
            Answer::No { .. } => None,
        }
    }
}
