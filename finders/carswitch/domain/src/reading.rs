use crate::query::Alternative;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reading {
    Search {
        alternatives: Vec<Alternative>,
        caveats: Vec<String>,
    },
    Unservable {
        reason: String,
    },
}

impl Reading {
    pub fn search(alternatives: Vec<Alternative>, caveats: Vec<String>) -> Self {
        Self::Search {
            alternatives,
            caveats,
        }
    }

    pub fn unservable(reason: String) -> Self {
        Self::Unservable { reason }
    }
}
