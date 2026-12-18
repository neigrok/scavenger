use uuid::{Uuid, uuid};

use crate::search::{CounterpartyId, OrderId};

// the namespace the shopper's items are named in
const ITEMS: Uuid = uuid!("d8c8f6f3-6f0d-4c0e-9d1a-5f6c1f7f2b63");

// where a finding is at the broker, which keeps its files
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FindingPlace {
    order: OrderId,
    slot: u64,
}

impl FindingPlace {
    pub fn new(order: OrderId, slot: u64) -> Self {
        Self { order, slot }
    }

    pub fn order(self) -> OrderId {
        self.order
    }

    pub fn slot(self) -> u64 {
        self.slot
    }
}

// one thing on offer as one counterparty knows it: an ad, a listing or a post, however often it is delivered
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ItemId(Uuid);

impl ItemId {
    pub fn new(id: Uuid) -> Self {
        Self(id)
    }

    // the item its counterparty knows by this ref; a finding without one is an item of its own
    pub fn found(
        counterparty: &CounterpartyId,
        reference: Option<&str>,
        place: FindingPlace,
    ) -> Self {
        let name = match reference {
            Some(reference) => format!("ref/{}/{reference}", counterparty.as_str()),
            None => format!("finding/{}/{}", place.order.uuid(), place.slot),
        };

        Self(Uuid::new_v5(&ITEMS, name.as_bytes()))
    }

    pub fn uuid(self) -> Uuid {
        self.0
    }
}

// one finding on an errand's order: an item, seen once
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Find {
    item: ItemId,
    counterparty: CounterpartyId,
    place: FindingPlace,
    title: String,
    url: Option<String>,
}

impl Find {
    pub fn new(
        item: ItemId,
        counterparty: CounterpartyId,
        place: FindingPlace,
        title: &str,
        url: Option<&str>,
    ) -> Self {
        Self {
            item,
            counterparty,
            place,
            title: title.to_owned(),
            url: url.map(str::to_owned),
        }
    }

    pub fn item(&self) -> ItemId {
        self.item
    }

    pub fn counterparty(&self) -> &CounterpartyId {
        &self.counterparty
    }

    pub fn place(&self) -> FindingPlace {
        self.place
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn url(&self) -> Option<&str> {
        self.url.as_deref()
    }
}

// a candidate's number within its errand, in the order they were found: how the models and the agent name it
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CandidateNumber(u32);

impl CandidateNumber {
    pub fn new(number: u32) -> Self {
        Self(number)
    }

    pub fn value(self) -> u32 {
        self.0
    }
}

// what its person pressed under it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Liked,
    Disliked,
}

// one thing on offer, found for an errand: its newest find, and every order it was found on
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    number: CandidateNumber,
    find: Find,
    orders: Vec<OrderId>,
    mark: Option<Mark>,
}

impl Candidate {
    pub fn new(number: CandidateNumber, find: Find) -> Self {
        let orders = vec![find.place.order];

        Self {
            number,
            find,
            orders,
            mark: None,
        }
    }

    // a candidate as it was kept
    pub fn restored(self, orders: Vec<OrderId>, mark: Option<Mark>) -> Self {
        Self {
            orders,
            mark,
            ..self
        }
    }

    pub fn found_again(self, find: &Find) -> Self {
        let mut orders = self.orders;
        if !orders.contains(&find.place.order) {
            orders.push(find.place.order);
        }

        Self {
            find: find.clone(),
            orders,
            ..self
        }
    }

    pub fn marked(self, mark: Mark) -> Self {
        Self {
            mark: Some(mark),
            ..self
        }
    }

    pub fn number(&self) -> CandidateNumber {
        self.number
    }

    pub fn find(&self) -> &Find {
        &self.find
    }

    pub fn orders(&self) -> &[OrderId] {
        &self.orders
    }

    pub fn mark(&self) -> Option<Mark> {
        self.mark
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_is_told_by_its_counterparty_and_ref_and_a_finding_without_one_is_an_item_of_its_own()
    {
        let order = OrderId::new(uuid!("11111111-1111-1111-1111-111111111111"));
        let big_shop = CounterpartyId::new("big-shop");
        let small_shop = CounterpartyId::new("small-shop");
        let first = FindingPlace::new(order, 1);
        let second = FindingPlace::new(order, 2);

        let items = [
            ItemId::found(&big_shop, Some("100"), first),
            ItemId::found(&big_shop, Some("200"), first),
            ItemId::found(&small_shop, Some("100"), first),
            ItemId::found(&big_shop, None, first),
            ItemId::found(&big_shop, None, second),
        ];
        let distinct = items.iter().collect::<std::collections::HashSet<_>>();

        assert_eq!(ItemId::found(&big_shop, Some("100"), second), items[0]);
        assert_eq!(distinct.len(), items.len());
    }
}
