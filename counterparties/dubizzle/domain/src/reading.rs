use crate::search::Search;

// what the model read an order as: the searches that would find it on Dubizzle, and what a listing may not
// say about it
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OrderReading {
    Search {
        searches: Vec<Search>,
        caveats: Vec<String>,
    },
    Unservable {
        reason: String,
    },
}
