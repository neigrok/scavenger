use crate::candidate::{FindingPlace, ItemId, Mark};
use crate::search::CounterpartyId;
use crate::task::TaskId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ListingNumber(u32);

impl ListingNumber {
    pub fn new(number: u32) -> Self {
        Self(number)
    }

    pub fn value(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    task: TaskId,
    number: ListingNumber,
    item: ItemId,
    counterparty: CounterpartyId,
    place: FindingPlace,
    title: String,
    url: Option<String>,
    mark: Option<Mark>,
}

impl Listing {
    pub fn new(
        task: TaskId,
        number: ListingNumber,
        item: ItemId,
        counterparty: CounterpartyId,
        place: FindingPlace,
        title: &str,
        url: Option<&str>,
    ) -> Self {
        Self {
            task,
            number,
            item,
            counterparty,
            place,
            title: title.to_owned(),
            url: url.map(str::to_owned),
            mark: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn restored(
        task: TaskId,
        number: ListingNumber,
        item: ItemId,
        counterparty: CounterpartyId,
        place: FindingPlace,
        title: &str,
        url: Option<&str>,
        mark: Option<Mark>,
    ) -> Self {
        Self {
            task,
            number,
            item,
            counterparty,
            place,
            title: title.to_owned(),
            url: url.map(str::to_owned),
            mark,
        }
    }

    pub fn task(&self) -> TaskId {
        self.task
    }

    pub fn number(&self) -> ListingNumber {
        self.number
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

    pub fn mark(&self) -> Option<Mark> {
        self.mark
    }

    pub fn with_mark(self, mark: Option<Mark>) -> Self {
        Self { mark, ..self }
    }
}
