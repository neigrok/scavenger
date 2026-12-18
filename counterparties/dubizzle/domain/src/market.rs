use std::collections::BTreeMap;

use counterparty_domain::market::{CHEAPEST, Market, Offer, Price};
use time::OffsetDateTime;

use crate::listing::{Listing, ListingId, ListingPage};
use crate::search::{Search, Section};

// what a market order's searches list on Dubizzle, each listing once in the section it was found in, and how many
// Dubizzle lists for them when that is more than were read
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listed {
    listings: BTreeMap<ListingId, (Section, Listing)>,
    lists: usize,
    cut: bool,
}

impl Listed {
    pub fn new() -> Self {
        Self::default()
    }

    // a search read: the listings its pages brought, how many Dubizzle lists for it, and whether all of them were read
    pub fn add(&mut self, section: Section, listings: &[Listing], lists: usize, all_read: bool) {
        for listing in listings {
            self.listings.entry(listing.id().clone()).or_insert_with(|| (section, listing.clone()));
        }

        self.lists += lists;
        self.cut |= !all_read;
    }

    // those whose own pages are read before the market is told: the cheapest, where the reasons for a price differ most
    pub fn cheapest(&self) -> Vec<(Section, Listing)> {
        let mut priced = self
            .listings
            .values()
            .filter(|(_, listing)| listing.price().is_some())
            .cloned()
            .collect::<Vec<_>>();

        priced.sort_by_key(|(_, listing)| listing.price());
        priced.truncate(CHEAPEST);

        priced
    }

    // the market, from the listings as their search showed them, or as their own pages show them where those were
    // read. A page Dubizzle no longer has is a listing gone since: `None` among the pages
    pub fn market(
        self,
        searches: &[Search],
        not_checked: &[String],
        pages: &BTreeMap<ListingId, Option<ListingPage>>,
        looked_at: OffsetDateTime,
    ) -> Market {
        let mut offers = Vec::new();
        let mut unpriced = 0;

        for (id, (section, listing)) in &self.listings {
            let page = match pages.get(id) {
                Some(None) => continue,
                Some(Some(page)) => Some(page),
                None => None,
            };

            let shown = page.map_or(listing, ListingPage::listing);

            let Some(price) = shown.price() else {
                unpriced += 1;
                continue;
            };

            let price = Price::whole(price.value(), "AED");
            let price = match section.rent_per() {
                Some(per) => price.per(per),
                None => price,
            };

            // where a home is moves its price as much as its size does
            let place = match section {
                Section::PropertyForRent | Section::PropertyForSale => shown.location(),
                Section::Motors | Section::RentalCars | Section::Classifieds => None,
            };

            let said = page.map(ListingPage::description).unwrap_or_default();
            let parts = [shown.title()]
                .into_iter()
                .chain(listing.particulars().iter().map(String::as_str))
                .chain(place)
                .chain([said])
                .collect::<Vec<_>>();

            let fields = match page {
                Some(page) => page
                    .details()
                    .iter()
                    .map(|(label, value)| format!("{label}: {value}"))
                    .collect::<Vec<_>>(),
                None => listing.particulars().to_vec(),
            };
            let location = shown.location().map(|location| format!("Location: {location}"));
            let description = [shown.title().to_owned()]
                .into_iter()
                .chain(fields)
                .chain(location)
                .collect::<Vec<_>>()
                .join("\n");
            let description = format!("{description}\n\n{said}");

            let offer = Offer::new(price, &parts, &description).with_url(shown.url());
            let offer = match page {
                Some(_) => offer.opened(),
                None => offer,
            };

            offers.push(offer);
        }

        let segment = searches.iter().map(Search::describe).collect::<Vec<_>>().join("; or ");
        let market = Market::new(&segment, "Dubizzle", looked_at, offers, unpriced)
            .with_not_checked(not_checked.to_vec());

        match self.cut {
            true => market.with_listed(self.lists),
            false => market,
        }
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;
    use crate::listing::Aed;
    use crate::search::Emirate;

    fn tesla(id: &str, price: Option<u64>, particulars: &[&str]) -> Listing {
        Listing::new(
            ListingId::new(id),
            "Tesla Model 3",
            price.map(Aed::new),
            &format!("https://uae.dubizzle.com/motors/{id}"),
        )
        .with_particulars(particulars.iter().map(|particular| (*particular).to_owned()).collect())
    }

    #[test]
    fn a_market_tells_each_listing_once_the_cheapest_as_their_pages_show_them_and_none_that_is_gone()
     {
        let teslas = Search::new(Section::Motors, "tesla model 3", None, Some(Emirate::Dubai));
        let mut listed = Listed::new();

        listed.add(
            Section::Motors,
            &[
                tesla("1", Some(21000), &["2019", "160000 km"]),
                tesla("2", Some(27500), &["2019"]),
                tesla("3", None, &["2020"]),
                tesla("4", Some(96000), &["2022", "48000 km", "GCC Specs"]),
            ],
            9,
            false,
        );
        listed.add(
            Section::Motors,
            &[tesla("1", Some(21000), &["2019"])],
            1,
            true,
        );

        let cheapest = listed
            .cheapest()
            .iter()
            .map(|(_, listing)| listing.id().as_str().to_owned())
            .collect::<Vec<_>>();

        let dead = ListingPage::new(
            tesla("1", Some(20000), &[]),
            "Battery dead,\nsold as is",
            BTreeMap::from([("Year".to_owned(), "2019".to_owned())]),
            Vec::new(),
        );
        let pages = BTreeMap::from([
            (ListingId::new("1"), Some(dead)),
            (ListingId::new("2"), None),
        ]);
        let market = listed.market(
            &[teslas],
            &["the year".to_owned()],
            &pages,
            datetime!(2026-12-16 06:04 UTC),
        );

        assert_eq!(cheapest, ["1", "2", "4"]);
        assert_eq!(
            market.text(),
            "\"tesla model 3\" in Motors, in Dubai, on Dubizzle at 2026-12-16 06:04 UTC.\n\
             3 listings, the newest of the 10 it lists, 1 of them without a price. Only the cheapest was opened; \
             the others show no more than the search lists.\n\
             Not checked: the year.\n\
             \n\
             AED 20,000 · 1 · Tesla Model 3 · 2019 · 160000 km · Battery dead, sold as is\n\
             AED 96,000 · 2 · Tesla Model 3 · 2022 · 48000 km · GCC Specs\n"
        );
        assert_eq!(
            market.lines().iter().map(|(_, offer)| offer.description()).collect::<Vec<_>>(),
            [
                "Tesla Model 3\nYear: 2019\n\nBattery dead,\nsold as is",
                "Tesla Model 3\n2022\n48000 km\nGCC Specs"
            ]
        );
    }
}
