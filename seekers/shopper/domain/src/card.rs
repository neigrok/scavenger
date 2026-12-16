use crate::message::MessageNumber;
use crate::people::TelegramId;
use crate::request::RequestId;
use crate::sighting::ItemId;

// what a card says of its item
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardFace {
    title: String,
    reason: String,
    // what is new since its person saw the item before
    change: Option<String>,
    url: Option<String>,
}

impl CardFace {
    pub fn new(title: &str, reason: &str, change: Option<&str>, url: Option<&str>) -> Self {
        Self {
            title: title.to_owned(),
            reason: reason.to_owned(),
            change: change.map(str::to_owned),
            url: url.map(str::to_owned),
        }
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn reason(&self) -> &str {
        &self.reason
    }

    pub fn change(&self) -> Option<&str> {
        self.change.as_deref()
    }

    pub fn url(&self) -> Option<&str> {
        self.url.as_deref()
    }
}

// an item shown for a request, as a message in its person's chat
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    person: TelegramId,
    number: MessageNumber,
    request: RequestId,
    item: ItemId,
    face: CardFace,
}

impl Card {
    // how many of a person's newest cards the agent reads
    pub const SHOWN: usize = 20;

    pub fn new(
        person: TelegramId,
        number: MessageNumber,
        request: RequestId,
        item: ItemId,
        face: CardFace,
    ) -> Self {
        Self {
            person,
            number,
            request,
            item,
            face,
        }
    }

    pub fn person(&self) -> TelegramId {
        self.person
    }

    pub fn number(&self) -> MessageNumber {
        self.number
    }

    pub fn request(&self) -> RequestId {
        self.request
    }

    pub fn item(&self) -> ItemId {
        self.item
    }

    pub fn face(&self) -> &CardFace {
        &self.face
    }
}
