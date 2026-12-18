use std::collections::BTreeMap;

use crate::listing::{Listing, ListingId};
use crate::search::Search;

// what each of an order's searches found so far, and what of it the order is still owed
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Finds {
    found: BTreeMap<Search, BTreeMap<ListingId, Listing>>,
    owed: BTreeMap<Search, Vec<Listing>>,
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
}
