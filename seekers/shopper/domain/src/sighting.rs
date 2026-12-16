use std::fmt;

use time::OffsetDateTime;
use uuid::{Uuid, uuid};

// the namespace the shopper's items are named in
const ITEMS: Uuid = uuid!("d8c8f6f3-6f0d-4c0e-9d1a-5f6c1f7f2b63");

// where a finding is at the broker, which keeps its files
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FindingPlace {
    order: Uuid,
    slot: u64,
}

impl FindingPlace {
    pub fn new(order: Uuid, slot: u64) -> Self {
        Self { order, slot }
    }

    pub fn order(self) -> Uuid {
        self.order
    }

    pub fn slot(self) -> u64 {
        self.slot
    }
}

// one thing on offer as one finder knows it: an ad, a listing or a post, however often it is delivered
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ItemId(Uuid);

impl ItemId {
    pub fn new(id: Uuid) -> Self {
        Self(id)
    }

    // the item its finder knows by this ref
    pub fn referenced(finder: &str, reference: &str) -> Self {
        Self(Uuid::new_v5(
            &ITEMS,
            format!("ref/{finder}/{reference}").as_bytes(),
        ))
    }

    // a finding without a ref is an item of its own
    pub fn unreferenced(place: FindingPlace) -> Self {
        Self(Uuid::new_v5(
            &ITEMS,
            format!("finding/{}/{}", place.order, place.slot).as_bytes(),
        ))
    }

    pub fn uuid(self) -> Uuid {
        self.0
    }
}

impl fmt::Display for ItemId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

// tells one text from another without reading either: the sha256 of each file that makes it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextDigest(String);

impl TextDigest {
    pub fn new(digest: &str) -> Self {
        Self(digest.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

// one finding, as its item seen once
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sighting {
    item: ItemId,
    place: FindingPlace,
    // when the broker's log took it: the log is read at least once, and a later one is news
    seen_at: OffsetDateTime,
    title: String,
    url: Option<String>,
    text: TextDigest,
}

impl Sighting {
    pub fn new(
        item: ItemId,
        place: FindingPlace,
        seen_at: OffsetDateTime,
        title: &str,
        url: Option<&str>,
        text: TextDigest,
    ) -> Self {
        Self {
            item,
            place,
            seen_at,
            title: title.to_owned(),
            url: url.map(str::to_owned),
            text,
        }
    }

    pub fn item(&self) -> ItemId {
        self.item
    }

    pub fn place(&self) -> FindingPlace {
        self.place
    }

    pub fn seen_at(&self) -> OffsetDateTime {
        self.seen_at
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn url(&self) -> Option<&str> {
        self.url.as_deref()
    }

    pub fn text(&self) -> &TextDigest {
        &self.text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_is_told_by_its_finder_and_ref_and_a_finding_without_one_is_an_item_of_its_own() {
        let order = uuid!("11111111-1111-1111-1111-111111111111");

        let items = [
            ItemId::referenced("big-shop", "100"),
            ItemId::referenced("big-shop", "200"),
            ItemId::referenced("small-shop", "100"),
            ItemId::unreferenced(FindingPlace::new(order, 1)),
            ItemId::unreferenced(FindingPlace::new(order, 2)),
        ];
        let distinct = items.iter().collect::<std::collections::HashSet<_>>();

        assert_eq!(ItemId::referenced("big-shop", "100"), items[0]);
        assert_eq!(distinct.len(), items.len());
    }
}
