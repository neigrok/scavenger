use crate::buying::condition::Condition;
use crate::buying::dossier::Dossier;
use crate::buying::value::{Value, Variable};
use crate::listing::ListingNumber;

// which offers to look at, in what order, and what of them
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferQuery {
    conditions: Vec<Condition>,
    sorted_by: Variable,
    is_descending: bool,
    columns: Vec<Variable>,
    skip: usize,
    most: usize,
}

impl OfferQuery {
    pub const MOST: usize = 60;

    pub fn new(
        conditions: Vec<Condition>,
        sorted_by: Variable,
        is_descending: bool,
        columns: Vec<Variable>,
        skip: usize,
        most: usize,
    ) -> Self {
        Self {
            conditions,
            sorted_by,
            is_descending,
            columns,
            skip,
            most: most.clamp(1, Self::MOST),
        }
    }

    pub fn columns(&self) -> &[Variable] {
        &self.columns
    }

    pub fn skip(&self) -> usize {
        self.skip
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferRow {
    listing: ListingNumber,
    values: Vec<Option<Value>>,
}

impl OfferRow {
    pub fn listing(&self) -> ListingNumber {
        self.listing
    }

    pub fn values(&self) -> &[Option<Value>] {
        &self.values
    }
}

// the offers a query finds: every condition has to hold, and what isn't said doesn't
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferTable {
    rows: Vec<OfferRow>,
    found: usize,
}

impl OfferTable {
    pub fn new(dossiers: &[Dossier], query: &OfferQuery) -> Self {
        let holds = |dossier: &&Dossier| {
            query.conditions.iter().all(|condition| {
                dossier.value(condition.variable()).and_then(|value| condition.holds(value))
                    == Some(true)
            })
        };
        let mut found = dossiers.iter().filter(holds).collect::<Vec<_>>();
        let count = found.len();

        // an offer that doesn't say what they are sorted by goes last, either way
        found.sort_by(|one, another| {
            let sorted = (one.value(&query.sorted_by), another.value(&query.sorted_by));

            match sorted {
                (Some(one), Some(another)) if query.is_descending => another.cmp(one),
                (Some(one), Some(another)) => one.cmp(another),
                (one, another) => another.is_some().cmp(&one.is_some()),
            }
        });

        let rows = found.into_iter().skip(query.skip).take(query.most).map(|dossier| OfferRow {
            listing: dossier.listing(),
            values: query.columns.iter().map(|column| dossier.value(column).cloned()).collect(),
        });

        Self {
            rows: rows.collect(),
            found: count,
        }
    }

    pub fn rows(&self) -> &[OfferRow] {
        &self.rows
    }

    pub fn found(&self) -> usize {
        self.found
    }
}
