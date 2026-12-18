use std::collections::BTreeMap;

use time::OffsetDateTime;

use crate::ad::{Ad, ListingId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    ads: Vec<Ad>,
    last_page: Option<u16>,
    total: Option<u32>,
}

impl Listing {
    pub fn new(ads: Vec<Ad>, last_page: Option<u16>, total: Option<u32>) -> Self {
        Self {
            ads,
            last_page,
            total,
        }
    }

    pub fn ads(&self) -> &[Ad] {
        &self.ads
    }

    pub fn last_page(&self) -> Option<u16> {
        self.last_page
    }

    pub fn total(&self) -> Option<u32> {
        self.total
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Live {
    ad: Ad,
    read_at: OffsetDateTime,
    delivered_at: Option<OffsetDateTime>,
}

impl Live {
    pub fn ad(&self) -> &Ad {
        &self.ad
    }

    pub fn read_at(&self) -> OffsetDateTime {
        self.read_at
    }

    pub fn delivered_at(&self) -> Option<OffsetDateTime> {
        self.delivered_at
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Index {
    live: BTreeMap<ListingId, Live>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refresh<'a> {
    Walked(&'a [Ad]),
    Latest(&'a [Ad]),
    Read {
        listing: ListingId,
        ad: Option<&'a Ad>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changed {
    added: Vec<Ad>,
    changed: Vec<Ad>,
    gone: Vec<ListingId>,
}

impl Changed {
    pub fn added(&self) -> &[Ad] {
        &self.added
    }

    pub fn changed(&self) -> &[Ad] {
        &self.changed
    }

    pub fn gone(&self) -> &[ListingId] {
        &self.gone
    }

    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.changed.is_empty() && self.gone.is_empty()
    }
}

impl Index {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.live.len()
    }

    pub fn is_empty(&self) -> bool {
        self.live.is_empty()
    }

    pub fn find(&self, listing: ListingId) -> Option<&Ad> {
        self.live.get(&listing).map(Live::ad)
    }

    pub fn read_at(&self, listing: ListingId) -> Option<OffsetDateTime> {
        self.live.get(&listing).map(Live::read_at)
    }

    pub fn ads(&self) -> impl Iterator<Item = &Ad> {
        self.live.values().map(Live::ad)
    }

    pub fn live(&self) -> impl Iterator<Item = &Live> {
        self.live.values()
    }

    pub fn apply(&mut self, refresh: Refresh<'_>, now: OffsetDateTime) -> Changed {
        match refresh {
            Refresh::Walked(seen) => self.walked(seen, now),
            Refresh::Latest(seen) => self.seen(seen, now),
            Refresh::Read { listing, ad } => self.read(listing, ad, now),
        }
    }

    pub fn delivered(&mut self, listing: ListingId, at: OffsetDateTime) {
        if let Some(live) = self.live.get_mut(&listing) {
            live.delivered_at = Some(at);
        }
    }

    fn walked(&mut self, seen: &[Ad], now: OffsetDateTime) -> Changed {
        let mut walked = BTreeMap::new();
        let mut added = Vec::new();
        let mut changed = Vec::new();

        for ad in seen {
            let listing = ad.listing();
            let ad = self.keep_body(ad);
            let before = self.live.get(&listing);

            match before {
                None => added.push(ad.clone()),
                Some(before) if before.ad() != &ad => changed.push(ad.clone()),
                Some(_) => {}
            }

            walked.insert(
                listing,
                Live {
                    ad,
                    read_at: now,
                    delivered_at: before.and_then(Live::delivered_at),
                },
            );
        }

        let gone =
            self.live.keys().filter(|listing| !walked.contains_key(listing)).copied().collect();

        self.live = walked;

        Changed {
            added,
            changed,
            gone,
        }
    }

    fn seen(&mut self, seen: &[Ad], now: OffsetDateTime) -> Changed {
        let mut changed = Changed::default();

        for ad in seen {
            let listing = ad.listing();
            let ad = self.keep_body(ad);
            let before = self.live.get(&listing);

            match before {
                None => changed.added.push(ad.clone()),
                Some(before) if before.ad() != &ad => changed.changed.push(ad.clone()),
                Some(_) => {}
            }

            let delivered_at = before.and_then(Live::delivered_at);

            self.live.insert(
                listing,
                Live {
                    ad,
                    read_at: now,
                    delivered_at,
                },
            );
        }

        changed
    }

    fn read(&mut self, listing: ListingId, ad: Option<&Ad>, now: OffsetDateTime) -> Changed {
        let Some(ad) = ad else {
            return match self.live.remove(&listing) {
                Some(_) => Changed {
                    gone: vec![listing],
                    ..Changed::default()
                },
                None => Changed::default(),
            };
        };

        let ad = self.keep_body(ad);
        let before = self.live.get(&listing);
        let was_known = before.is_some();
        let altered = before.is_some_and(|before| before.ad() != &ad);
        let delivered_at = before.and_then(Live::delivered_at);

        self.live.insert(
            listing,
            Live {
                ad: ad.clone(),
                read_at: now,
                delivered_at,
            },
        );

        if !was_known {
            return Changed {
                added: vec![ad],
                ..Changed::default()
            };
        }

        if !altered {
            return Changed::default();
        }

        Changed {
            changed: vec![ad],
            ..Changed::default()
        }
    }

    fn keep_body(&self, ad: &Ad) -> Ad {
        match self.live.get(&ad.listing()) {
            Some(before) if ad.body().is_none() => {
                ad.clone().with_body(before.ad().body().cloned())
            }
            _ => ad.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;
    use crate::ad::{Aed, Car, Kilometres, Year};
    use crate::catalogue::{BodySlug, CitySlug, MakeSlug, ModelSlug};

    fn read_at() -> OffsetDateTime {
        datetime!(2026-12-13 09:00 +04:00)
    }

    fn ad(listing: u64, price: i64) -> Ad {
        let car = Car::new(
            MakeSlug::new("toyota").unwrap(),
            ModelSlug::new("camry").unwrap(),
            Year::new(2020),
            None,
            Some(BodySlug::new("suv").unwrap()),
        );

        Ad::new(
            ListingId::new(listing),
            CitySlug::new("dubai").unwrap(),
            car,
            Kilometres::new(84000),
            Aed::new(price),
        )
    }

    #[test]
    fn a_walk_rebuilds_the_index_and_names_what_left_it() {
        let mut index = Index::new();
        let first = index.apply(Refresh::Walked(&[ad(1, 50000), ad(2, 60000)]), read_at());

        assert_eq!(first.added().len(), 2);

        let second = index.apply(Refresh::Walked(&[ad(1, 49000), ad(3, 70000)]), read_at());

        assert_eq!(second.added().len(), 1);
        assert_eq!(second.changed().len(), 1);
        assert_eq!(second.gone(), [ListingId::new(2)]);
        assert_eq!(index.len(), 2);
    }

    #[test]
    fn a_listing_without_a_body_keeps_the_one_the_walk_found() {
        let mut index = Index::new();
        index.apply(Refresh::Walked(&[ad(1, 50000)]), read_at());

        let priced = ad(1, 50000).with_body(None);
        index.apply(Refresh::Latest(&[priced]), read_at());

        assert_eq!(
            index.find(ListingId::new(1)).unwrap().body(),
            Some(&BodySlug::new("suv").unwrap())
        );
    }

    #[test]
    fn a_latest_read_adds_and_names_a_new_price() {
        let mut index = Index::new();
        index.apply(Refresh::Walked(&[ad(1, 50000)]), read_at());

        let added = index.apply(Refresh::Latest(&[ad(2, 60000)]), read_at());
        assert_eq!(added.added().len(), 1);

        let changed = index.apply(Refresh::Latest(&[ad(1, 53000)]), read_at());
        assert_eq!(changed.changed().len(), 1);
        assert_eq!(changed.added().len(), 0);
    }

    #[test]
    fn a_hot_read_that_finds_nothing_drops_the_ad() {
        let mut index = Index::new();
        index.apply(Refresh::Walked(&[ad(1, 50000)]), read_at());

        let gone = index.apply(
            Refresh::Read {
                listing: ListingId::new(1),
                ad: None,
            },
            read_at(),
        );

        assert_eq!(gone.gone(), [ListingId::new(1)]);
        assert!(index.is_empty());
    }

    #[test]
    fn an_ad_read_at_the_price_it_had_changes_nothing() {
        let mut index = Index::new();
        index.apply(Refresh::Walked(&[ad(1, 50000)]), read_at());

        let quiet = index.apply(
            Refresh::Read {
                listing: ListingId::new(1),
                ad: Some(&ad(1, 50000)),
            },
            read_at(),
        );

        assert!(quiet.is_empty());
    }

    #[test]
    fn a_read_stamps_the_moment_and_a_walk_keeps_the_delivery() {
        let mut index = Index::new();
        index.apply(Refresh::Walked(&[ad(1, 50000)]), read_at());

        index.delivered(ListingId::new(1), read_at());

        index.apply(Refresh::Walked(&[ad(1, 50000)]), read_at());

        let live = index.live().next().unwrap();

        assert_eq!(live.read_at(), read_at());
        assert_eq!(live.delivered_at(), Some(read_at()));
    }
}
