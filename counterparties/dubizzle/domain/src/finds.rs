use std::collections::{BTreeMap, BTreeSet};

use counterparty_domain::roll::Roll;

use crate::listing::{Listing, ListingId};
use crate::search::Search;

// what each of an order's searches found so far, and what of it the order is still owed
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Finds {
    found: BTreeMap<Search, BTreeMap<ListingId, Listing>>,
    owed: BTreeMap<Search, Vec<Listing>>,
    // the searches read to their last page once
    read_whole: BTreeSet<Search>,
}

impl Finds {
    pub fn new() -> Self {
        Self::default()
    }

    // what a read of the search brought. The order is owed what fits and wasn't found before, or was at another price.
    // Every listing read is kept, fitting or not: what a page showed decides whether the pages after it are known
    pub fn add(&mut self, search: &Search, listings: &[Listing]) {
        let found = self.found.entry(search.clone()).or_default();

        for listing in listings {
            let known = found.get(listing.id()).map(Listing::price);

            if known == Some(listing.price()) {
                continue;
            }

            found.insert(listing.id().clone(), listing.clone());

            if search.admits(listing) {
                self.owed.entry(search.clone()).or_default().push(listing.clone());
            }
        }
    }

    // the search lists nothing beside what it found
    pub fn add_whole(&mut self, search: &Search) {
        self.read_whole.insert(search.clone());
    }

    // all that the searches list and the order wants, once each of them was read
    pub fn roll(&self, searches: &[Search]) -> Option<Roll> {
        let mut refs = BTreeSet::new();

        for search in searches {
            let found = self.found.get(search)?;
            let wanted = found.values().filter(|listing| search.admits(listing));

            refs.extend(wanted.map(|listing| listing.id().as_str().to_owned()));
        }

        let is_whole = searches.iter().all(|search| self.read_whole.contains(search));

        Some(Roll::new(refs, is_whole))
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

    // one that couldn't be delivered is owed still
    pub fn owe(&mut self, search: &Search, listing: Listing) {
        self.owed.entry(search.clone()).or_default().push(listing);
    }

    pub fn take_owed(&mut self, search: &Search) -> Vec<Listing> {
        self.owed.remove(search).unwrap_or_default()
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
    fn a_listing_is_owed_once_and_again_at_another_price_or_when_it_couldnt_be_delivered() {
        let sofas = Search::new(Section::Classifieds, "corner sofa", None, None);
        let mut finds = Finds::new();
        let mut owed = Vec::new();

        for (first, second) in [(900, 500), (900, 500), (700, 500)] {
            finds.add(&sofas, &[sofa("101", first), sofa("102", second)]);
            let taken = finds.take_owed(&sofas);

            owed.push(taken.iter().map(Listing::item).collect::<Vec<_>>());
        }

        finds.owe(&sofas, sofa("101", 700));

        assert_eq!(
            owed,
            [
                vec!["dubizzle:101:900", "dubizzle:102:500"],
                vec![],
                vec!["dubizzle:101:700"]
            ]
        );
        assert_eq!(finds.take_owed(&sofas), [sofa("101", 700)]);
        assert!(finds.knows_all(&sofas, &[sofa("101", 700)]));
        assert!(!finds.knows_all(&sofas, &[sofa("101", 700), sofa("103", 300)]));
    }

    #[test]
    fn a_listing_priced_past_its_search_is_known_but_owed_only_once_its_price_fits() {
        let sofas = Search::new(
            Section::Classifieds,
            "corner sofa",
            Some(Aed::new(800)),
            None,
        );
        let mut finds = Finds::new();

        finds.add(&sofas, &[sofa("101", 900)]);
        let known_past_its_price = finds.knows_all(&sofas, &[sofa("101", 900)]);
        let owed_past_its_price = finds.take_owed(&sofas);

        finds.add(&sofas, &[sofa("101", 700)]);

        assert!(known_past_its_price);
        assert_eq!(owed_past_its_price, []);
        assert_eq!(finds.take_owed(&sofas), [sofa("101", 700)]);
    }

    #[test]
    fn a_roll_waits_for_every_search_and_is_whole_only_when_each_was_read_to_its_end() {
        let sofas = Search::new(
            Section::Classifieds,
            "corner sofa",
            Some(Aed::new(800)),
            None,
        );
        let lamps = Search::new(Section::Classifieds, "big lamp", None, None);
        let searches = [sofas.clone(), lamps.clone()];
        let roll = |refs: &[&str], is_whole| {
            Roll::new(
                refs.iter().map(|&named| named.to_owned()).collect(),
                is_whole,
            )
        };
        let mut finds = Finds::new();

        // the dear one is listed, but isn't what the order wants
        finds.add(&sofas, &[sofa("101", 700), sofa("102", 900)]);
        finds.add_whole(&sofas);
        let half_read = finds.roll(&searches);

        finds.add(&lamps, &[sofa("101", 700), sofa("103", 300)]);
        let cut_short = finds.roll(&searches);

        finds.add_whole(&lamps);
        let whole = finds.roll(&searches);

        assert_eq!(half_read, None);
        assert_eq!(cut_short, Some(roll(&["101", "103"], false)));
        assert_eq!(whole, Some(roll(&["101", "103"], true)));
    }
}
