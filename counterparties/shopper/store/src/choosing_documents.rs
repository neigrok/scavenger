use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use shopper_domain::choosing::choice::Wake;
use shopper_domain::choosing::pick::Pick;
use shopper_domain::listing::ListingNumber;

#[derive(Serialize, Deserialize)]
pub struct NumbersDocument(Vec<u32>);

impl From<&BTreeSet<ListingNumber>> for NumbersDocument {
    fn from(numbers: &BTreeSet<ListingNumber>) -> Self {
        Self(numbers.iter().map(|number| number.value()).collect())
    }
}

impl From<NumbersDocument> for BTreeSet<ListingNumber> {
    fn from(document: NumbersDocument) -> Self {
        document.0.into_iter().map(ListingNumber::new).collect()
    }
}

#[derive(Serialize, Deserialize)]
pub struct WakeDocument {
    query: String,
    known: NumbersDocument,
}

impl From<&Wake> for WakeDocument {
    fn from(wake: &Wake) -> Self {
        Self {
            query: wake.query().to_owned(),
            known: NumbersDocument::from(wake.known()),
        }
    }
}

impl From<WakeDocument> for Wake {
    fn from(document: WakeDocument) -> Self {
        Wake::new(&document.query, document.known.into())
    }
}

#[derive(Serialize, Deserialize)]
pub struct PickDocument {
    words: String,
    offers: Vec<u32>,
    seen: usize,
    unfinished: Vec<String>,
}

impl From<&Pick> for PickDocument {
    fn from(pick: &Pick) -> Self {
        Self {
            words: pick.words().to_owned(),
            offers: pick.offers().iter().map(|number| number.value()).collect(),
            seen: pick.seen(),
            unfinished: pick.unfinished().to_vec(),
        }
    }
}

impl From<PickDocument> for Pick {
    fn from(document: PickDocument) -> Self {
        let offers = document.offers.into_iter().map(ListingNumber::new).collect();

        Pick::new(&document.words, offers, document.seen, document.unfinished)
    }
}
