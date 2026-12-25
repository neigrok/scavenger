use crate::listing::ListingNumber;

// what an agent advises by its own judgement, in its own words, and the offers those words tell of
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    words: String,
    offers: Vec<ListingNumber>,
    seen: usize,
    // the sources that may have more than was seen
    unfinished: Vec<String>,
}

impl Pick {
    pub fn new(
        words: &str,
        offers: Vec<ListingNumber>,
        seen: usize,
        unfinished: Vec<String>,
    ) -> Self {
        Self {
            words: words.trim().to_owned(),
            offers,
            seen,
            unfinished,
        }
    }

    pub fn words(&self) -> &str {
        &self.words
    }

    pub fn offers(&self) -> &[ListingNumber] {
        &self.offers
    }

    pub fn seen(&self) -> usize {
        self.seen
    }

    pub fn unfinished(&self) -> &[String] {
        &self.unfinished
    }
}
