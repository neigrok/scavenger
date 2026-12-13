use std::collections::{BTreeMap, BTreeSet};

use crate::listing::{Listing, ListingId};
use crate::search::Search;

// what the hot searches found: kept only while an order wants the search, so nothing is read for no one
#[derive(Default)]
pub struct Index {
    found: BTreeMap<Search, BTreeMap<ListingId, Listing>>,
}

impl Index {
    pub fn new() -> Self {
        Self::default()
    }

    // what a read of the search brought that fits it and that it hadn't found, or had found at another price.
    // Every listing read is kept, fitting or not: Dubizzle's pages list every price, and what a page showed
    // decides whether the pages after it are known
    pub fn add(&mut self, search: &Search, listings: &[Listing]) -> Vec<Listing> {
        let found = self.found.entry(search.clone()).or_default();
        let mut news = Vec::new();

        for listing in listings {
            let known = found.get(listing.id()).map(Listing::price);

            if known == Some(listing.price()) {
                continue;
            }

            found.insert(listing.id().clone(), listing.clone());

            if search.admits(listing) {
                news.push(listing.clone());
            }
        }

        news
    }

    // a page the search found nothing new on: the pages after it, older, are known too
    pub fn knows_all(&self, search: &Search, listings: &[Listing]) -> bool {
        let Some(found) = self.found.get(search) else {
            return false;
        };

        listings
            .iter()
            .all(|listing| found.get(listing.id()).map(Listing::price) == Some(listing.price()))
    }

    pub fn is_indexed(&self, search: &Search) -> bool {
        self.found.contains_key(search)
    }

    // what the search found that fits it
    pub fn listings(&self, search: &Search) -> Vec<&Listing> {
        let Some(found) = self.found.get(search) else {
            return Vec::new();
        };

        found.values().filter(|listing| search.admits(listing)).collect()
    }

    // a search no order keeps hot is dropped with what it found: an order asking for it again reads it anew
    pub fn retain(&mut self, hot: &BTreeSet<Search>) {
        self.found.retain(|search, _| hot.contains(search));
    }

    pub fn len(&self) -> usize {
        self.found.len()
    }

    pub fn is_empty(&self) -> bool {
        self.found.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::listing::Aed;
    use crate::search::Section;

    fn sofa(id: &str, price: u64) -> Listing {
        Listing::new(
            ListingId::new(id),
            "Grey corner sofa",
            Some(Aed::new(price)),
            &format!("https://uae.dubizzle.com/classified/{id}"),
        )
    }

    #[test]
    fn a_listing_is_news_to_a_search_once_and_again_at_another_price() {
        let sofas = Search::new(Section::Classifieds, "corner sofa", None, None);
        let mut index = Index::new();

        let first = index.add(&sofas, &[sofa("101", 900), sofa("102", 500)]);
        let second = index.add(&sofas, &[sofa("101", 700), sofa("102", 500)]);

        let ids = |news: &[Listing]| news.iter().map(Listing::item).collect::<Vec<_>>();

        assert_eq!(ids(&first), ["dubizzle:101:900", "dubizzle:102:500"]);
        assert_eq!(ids(&second), ["dubizzle:101:700"]);
        assert!(index.knows_all(&sofas, &[sofa("101", 700)]));
        assert!(!index.knows_all(&sofas, &[sofa("101", 700), sofa("103", 300)]));
    }

    #[test]
    fn a_listing_priced_past_its_search_is_known_but_news_only_once_its_price_fits() {
        let sofas = Search::new(
            Section::Classifieds,
            "corner sofa",
            Some(Aed::new(800)),
            None,
        );
        let mut index = Index::new();

        let first = index.add(&sofas, &[sofa("101", 900), sofa("102", 500)]);
        let known_past_its_price = index.knows_all(&sofas, &[sofa("101", 900)]);
        let second = index.add(&sofas, &[sofa("101", 700)]);

        let first = first.iter().map(Listing::item).collect::<Vec<_>>();
        let second = second.iter().map(Listing::item).collect::<Vec<_>>();
        let fitting =
            index.listings(&sofas).iter().map(|listing| listing.item()).collect::<Vec<_>>();

        assert_eq!(first, ["dubizzle:102:500"]);
        assert!(known_past_its_price);
        assert_eq!(second, ["dubizzle:101:700"]);
        assert_eq!(fitting, ["dubizzle:101:700", "dubizzle:102:500"]);
    }

    #[test]
    fn a_search_gone_cold_is_dropped_with_what_it_found() {
        let sofas = Search::new(Section::Classifieds, "corner sofa", None, None);
        let lamps = Search::new(Section::Classifieds, "floor lamp", None, None);
        let mut index = Index::new();

        index.add(&sofas, &[sofa("101", 900)]);
        index.add(&lamps, &[sofa("201", 100)]);
        index.retain(&BTreeSet::from([lamps.clone()]));

        assert!(!index.is_indexed(&sofas));
        assert_eq!(index.listings(&lamps).len(), 1);
    }
}
