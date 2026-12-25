use crate::listing::ListingNumber;
use crate::message::MessageId;
use crate::task::TaskId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnswerId(i64);

impl AnswerId {
    pub fn new(id: i64) -> Self {
        Self(id)
    }

    pub fn value(self) -> i64 {
        self.0
    }
}

// what the shopper shows on a person's message in place of words, as a person would in a chat
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reaction {
    // read, and an answer is coming
    Seen,
    Agreed,
    Done,
    Glad,
    Thanks,
    Deal,
    Great,
    Funny,
    Pondering,
    Noted,
}

impl Reaction {
    // those the agent answers with; seeing a message is the shopper's own
    pub fn answering() -> [Self; 9] {
        [
            Reaction::Agreed,
            Reaction::Done,
            Reaction::Glad,
            Reaction::Thanks,
            Reaction::Deal,
            Reaction::Great,
            Reaction::Funny,
            Reaction::Pondering,
            Reaction::Noted,
        ]
    }

    // as Telegram shows it, among the few a bot may react with
    pub fn emoji(self) -> &'static str {
        match self {
            Reaction::Seen => "👀",
            Reaction::Agreed => "👍",
            Reaction::Done => "👌",
            Reaction::Glad => "❤",
            Reaction::Thanks => "🙏",
            Reaction::Deal => "🤝",
            Reaction::Great => "🔥",
            Reaction::Funny => "😁",
            Reaction::Pondering => "🤔",
            Reaction::Noted => "✍",
        }
    }

    pub fn from_emoji(emoji: &str) -> Option<Self> {
        let all = [Reaction::Seen].into_iter().chain(Self::answering());

        all.into_iter().find(|reaction| reaction.emoji() == emoji)
    }
}

// whether an answer has reached its person: one kept but unsent goes out on the next try
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    Unsent,
    // as this message; none for an answer with no words, or one sent before its message was kept. The bot it went
    // through may be another than the one it answers
    Sent(Option<MessageId>),
    // the chat won't take it, however often it is tried
    Refused,
}

// one listing of a task shown as a message of its own, after an answer's words
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Showing {
    task: TaskId,
    listing: ListingNumber,
}

impl Showing {
    pub fn new(task: TaskId, listing: ListingNumber) -> Self {
        Self { task, listing }
    }

    pub fn task(self) -> TaskId {
        self.task
    }

    pub fn listing(self) -> ListingNumber {
        self.listing
    }
}

// what the shopper answered a person, to everything they wrote up to the message it names: words, a reaction on that
// message, or both
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    id: Option<AnswerId>,
    answering: MessageId,
    text: String,
    reaction: Option<Reaction>,
    delivery: Delivery,
    // those still to be shown, in order
    showings: Vec<Showing>,
}

impl Answer {
    pub fn new(answering: MessageId, text: &str) -> Self {
        Self {
            id: None,
            answering,
            text: text.to_owned(),
            reaction: None,
            delivery: Delivery::Unsent,
            showings: Vec::new(),
        }
    }

    pub fn restored(
        id: AnswerId,
        answering: MessageId,
        text: &str,
        reaction: Option<Reaction>,
        delivery: Delivery,
        showings: Vec<Showing>,
    ) -> Self {
        Self {
            id: Some(id),
            answering,
            text: text.to_owned(),
            reaction,
            delivery,
            showings,
        }
    }

    pub fn id(&self) -> Option<AnswerId> {
        self.id
    }

    pub fn with_reaction(self, reaction: Option<Reaction>) -> Self {
        Self { reaction, ..self }
    }

    pub fn with_delivery(self, delivery: Delivery) -> Self {
        Self { delivery, ..self }
    }

    // as its words' message, or as a reaction alone
    pub fn sent(self, message: Option<MessageId>) -> Self {
        self.with_delivery(Delivery::Sent(message))
    }

    // nothing is shown after words the chat won't take
    pub fn refused(self) -> Self {
        self.with_showings(Vec::new()).with_delivery(Delivery::Refused)
    }

    pub fn with_showings(self, showings: Vec<Showing>) -> Self {
        Self { showings, ..self }
    }

    pub fn shown(self, showing: Showing) -> Self {
        let left = self.showings.iter().copied().filter(|left| *left != showing).collect();

        self.with_showings(left)
    }

    pub fn showings(&self) -> &[Showing] {
        &self.showings
    }

    pub fn is_delivered(&self) -> bool {
        self.delivery != Delivery::Unsent && self.showings.is_empty()
    }

    pub fn answering(&self) -> MessageId {
        self.answering
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    // an answer of a reaction alone says nothing in words
    pub fn has_words(&self) -> bool {
        !self.text.trim().is_empty()
    }

    pub fn reaction(&self) -> Option<Reaction> {
        self.reaction
    }

    pub fn delivery(&self) -> Delivery {
        self.delivery
    }
}
