use std::collections::BTreeMap;
use std::fmt;

use async_trait::async_trait;
use counterparty_domain::fingerprint::Fingerprint;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OrderId(Uuid);

impl OrderId {
    pub fn new(id: Uuid) -> Self {
        Self(id)
    }

    pub fn value(self) -> Uuid {
        self.0
    }
}

impl fmt::Display for OrderId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

// one item a counterparty delivers on one order is one reservation: a delivery cut off resumes in the same slot. The broker
// knows a reservation by its id alone, so another counterparty delivering an item of the same name has another
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ReservationId(Uuid);

impl ReservationId {
    pub fn new(order: OrderId, counterparty: &str, item: &str) -> Self {
        // the counterparty's own ids within the order's
        let namespace = Uuid::new_v5(&order.value(), counterparty.as_bytes());

        Self(Uuid::new_v5(&namespace, item.as_bytes()))
    }

    pub fn value(self) -> Uuid {
        self.0
    }
}

impl fmt::Display for ReservationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Seq(u64);

impl Seq {
    pub fn new(seq: u64) -> Self {
        Self(seq)
    }

    pub fn value(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SlotNumber(u32);

impl SlotNumber {
    pub fn new(number: u32) -> Self {
        Self(number)
    }

    pub fn value(self) -> u32 {
        self.0
    }
}

impl fmt::Display for SlotNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Budget {
    amount: String,
    currency: String,
}

impl Budget {
    pub fn new(amount: &str, currency: &str) -> Self {
        Self {
            amount: amount.to_owned(),
            currency: currency.to_owned(),
        }
    }

    pub fn amount(&self) -> &str {
        &self.amount
    }

    pub fn currency(&self) -> &str {
        &self.currency
    }
}

// what an order wants to be answered with: a finding for each thing that fits, the market of such things
// (docs/market-orders.md), a report on them (docs/report-orders.md), or research on which would do
// (docs/research-orders.md)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    Items,
    Market,
    Report,
    Research,
    // a kind newer than this counterparty
    Unknown,
}

impl Wanted {
    pub fn name(self) -> &'static str {
        match self {
            Wanted::Items => "things on offer",
            Wanted::Market => "a market",
            Wanted::Report => "a report",
            Wanted::Research => "research",
            Wanted::Unknown => "an answer of a kind unknown here",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    id: OrderId,
    content: String,
    wanted: Wanted,
    budget: Option<Budget>,
    published_at: OffsetDateTime,
    active_until: OffsetDateTime,
    is_recurring: bool,
}

impl Order {
    pub fn new(
        id: OrderId,
        content: &str,
        budget: Option<Budget>,
        published_at: OffsetDateTime,
        active_until: OffsetDateTime,
    ) -> Self {
        Self {
            id,
            content: content.to_owned(),
            wanted: Wanted::Items,
            budget,
            published_at,
            active_until,
            is_recurring: false,
        }
    }

    pub fn with_wanted(self, wanted: Wanted) -> Self {
        Self { wanted, ..self }
    }

    // one of a schedule's: the same was asked before, and is to be asked again
    pub fn recurring(self) -> Self {
        Self {
            is_recurring: true,
            ..self
        }
    }

    pub fn id(&self) -> OrderId {
        self.id
    }

    pub fn content(&self) -> &str {
        &self.content
    }

    pub fn wanted(&self) -> Wanted {
        self.wanted
    }

    pub fn budget(&self) -> Option<&Budget> {
        self.budget.as_ref()
    }

    pub fn published_at(&self) -> OffsetDateTime {
        self.published_at
    }

    pub fn active_until(&self) -> OffsetDateTime {
        self.active_until
    }

    pub fn is_recurring(&self) -> bool {
        self.is_recurring
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Yes,
    No,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Registered {
    after: Seq,
    offers: Vec<OrderId>,
}

impl Registered {
    pub fn new(after: Seq, offers: Vec<OrderId>) -> Self {
        Self { after, offers }
    }

    pub fn after(&self) -> Seq {
        self.after
    }

    pub fn offers(&self) -> &[OrderId] {
        &self.offers
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Published(OrderId),
    Ended(OrderId),
}

// an active order the counterparty placed in service of one it took, and that one
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Serving {
    order: OrderId,
    serves: OrderId,
}

impl Serving {
    pub fn new(order: OrderId, serves: OrderId) -> Self {
        Self { order, serves }
    }

    pub fn order(&self) -> OrderId {
        self.order
    }

    pub fn serves(&self) -> OrderId {
        self.serves
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Feed {
    after: Seq,
    events: Vec<Event>,
}

impl Feed {
    pub fn new(after: Seq, events: Vec<Event>) -> Self {
        Self { after, events }
    }

    pub fn after(&self) -> Seq {
        self.after
    }

    pub fn events(&self) -> &[Event] {
        &self.events
    }
}

// open while its counterparty fills it; closed once ready, released, or expired with its order
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotState {
    Open,
    Ready,
    Released,
    Expired,
}

impl SlotState {
    pub fn is_closed(self) -> bool {
        match self {
            SlotState::Open => false,
            SlotState::Ready | SlotState::Released | SlotState::Expired => true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    number: SlotNumber,
    reservation: ReservationId,
    state: SlotState,
}

impl Slot {
    pub fn new(number: SlotNumber, reservation: ReservationId, state: SlotState) -> Self {
        Self {
            number,
            reservation,
            state,
        }
    }

    pub fn number(&self) -> SlotNumber {
        self.number
    }

    pub fn reservation(&self) -> ReservationId {
        self.reservation
    }

    pub fn state(&self) -> SlotState {
        self.state
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    reference: Option<String>,
    closed_at: OffsetDateTime,
}

impl Finding {
    pub fn new(reference: Option<String>, closed_at: OffsetDateTime) -> Self {
        Self {
            reference,
            closed_at,
        }
    }

    pub fn reference(&self) -> Option<&str> {
        self.reference.as_deref()
    }

    pub fn closed_at(&self) -> OffsetDateTime {
        self.closed_at
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    name: String,
    media_type: String,
    bytes: Vec<u8>,
}

impl File {
    pub fn new(name: &str, media_type: &str, bytes: Vec<u8>) -> Self {
        Self {
            name: name.to_owned(),
            media_type: media_type.to_owned(),
            bytes,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn media_type(&self) -> &str {
        &self.media_type
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Envelope {
    observed_at: OffsetDateTime,
    title: String,
    url: Option<String>,
    reference: Option<String>,
    roles: BTreeMap<String, String>,
    fingerprint: Option<Fingerprint>,
    fingerprints: BTreeMap<String, Fingerprint>,
}

impl Envelope {
    // the broker takes a title of one line and at most this many bytes
    const TITLE: usize = 300;

    // a title made of another's words, as a model's, is put on one line and cut to fit, so the broker always takes it
    pub fn new(observed_at: OffsetDateTime, title: &str) -> Self {
        let line = title.split_whitespace().collect::<Vec<_>>().join(" ");
        let title = match line.len() <= Self::TITLE {
            true => line,
            false => {
                let room = Self::TITLE - '…'.len_utf8();
                let fitting =
                    line.char_indices().take_while(|(at, letter)| at + letter.len_utf8() <= room);
                let cut = fitting.map(|(_, letter)| letter).collect::<String>();

                format!("{}…", cut.trim_end())
            }
        };

        Self {
            observed_at,
            title,
            url: None,
            reference: None,
            roles: BTreeMap::new(),
            fingerprint: None,
            fingerprints: BTreeMap::new(),
        }
    }

    pub fn with_observed_at(self, observed_at: OffsetDateTime) -> Self {
        Self {
            observed_at,
            ..self
        }
    }

    pub fn with_url(self, url: &str) -> Self {
        Self {
            url: Some(url.to_owned()),
            ..self
        }
    }

    pub fn with_reference(self, reference: &str) -> Self {
        Self {
            reference: Some(reference.to_owned()),
            ..self
        }
    }

    pub fn with_role(mut self, file: &str, role: &str) -> Self {
        self.roles.insert(file.to_owned(), role.to_owned());

        self
    }

    // what the whole finding is known by, so it can be repeated when it is found the same again
    pub fn with_fingerprint(self, fingerprint: Fingerprint) -> Self {
        Self {
            fingerprint: Some(fingerprint),
            ..self
        }
    }

    // a file the slot isn't sent is one posted before with the same fingerprint
    pub fn with_file_fingerprint(mut self, file: &str, fingerprint: Fingerprint) -> Self {
        self.fingerprints.insert(file.to_owned(), fingerprint);

        self
    }

    pub fn observed_at(&self) -> OffsetDateTime {
        self.observed_at
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn url(&self) -> Option<&str> {
        self.url.as_deref()
    }

    pub fn reference(&self) -> Option<&str> {
        self.reference.as_deref()
    }

    pub fn roles(&self) -> &BTreeMap<String, String> {
        &self.roles
    }

    pub fn fingerprint(&self) -> Option<&Fingerprint> {
        self.fingerprint.as_ref()
    }

    pub fn fingerprints(&self) -> &BTreeMap<String, Fingerprint> {
        &self.fingerprints
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeated {
    Posted(SlotNumber),
    // its slot was closed before
    Closed,
    // the counterparty posted no finding with the fingerprint
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BrokerError {
    #[error("the broker can't be reached: {reason}")]
    Unreachable { reason: String },
    #[error("the broker refused {call}: {status} {code}: {message}")]
    Refused {
        call: String,
        status: u16,
        code: String,
        message: String,
    },
    #[error("the broker's answer to {call} can't be read: {reason}")]
    Unreadable { call: String, reason: String },
    #[error("the broker doesn't know the cursor: {message}")]
    CursorUnknown { message: String },
    #[error("the order {order} is no longer active")]
    NotActive { order: OrderId },
    #[error("slot {slot} of the order {order} is no longer open")]
    SlotClosed { order: OrderId, slot: SlotNumber },
    #[error("the broker holds another answer for the order {order}")]
    AnswerFinal { order: OrderId },
}

impl BrokerError {
    // the order closed while the counterparty was still working on it: nothing to retry or release
    pub fn closed_order(&self) -> bool {
        match self {
            BrokerError::NotActive { .. } | BrokerError::SlotClosed { .. } => true,
            BrokerError::Unreachable { .. }
            | BrokerError::Refused { .. }
            | BrokerError::Unreadable { .. }
            | BrokerError::CursorUnknown { .. }
            | BrokerError::AnswerFinal { .. } => false,
        }
    }
}

#[async_trait]
pub trait Broker: Send + Sync {
    // the client the counterparty is to the broker, as its token says
    fn counterparty(&self) -> &str;

    async fn register(&self) -> Result<Registered, BrokerError>;

    async fn order(&self, order: OrderId) -> Result<Option<Order>, BrokerError>;

    async fn feed(&self, after: Seq) -> Result<Feed, BrokerError>;

    async fn answer(
        &self,
        order: OrderId,
        verdict: Verdict,
        reason: &str,
    ) -> Result<(), BrokerError>;

    // says that the counterparty has looked through all its place has for the order now, or what it keeps missing of it.
    // Either said again changes nothing, and once it was through it stays so
    async fn looked(&self, order: OrderId, missed: Option<&str>) -> Result<(), BrokerError>;

    async fn slots(&self, order: OrderId) -> Result<Vec<Slot>, BrokerError>;

    async fn reserve(
        &self,
        order: OrderId,
        reservation: ReservationId,
    ) -> Result<SlotNumber, BrokerError>;

    async fn upload(
        &self,
        order: OrderId,
        slot: SlotNumber,
        file: &File,
    ) -> Result<(), BrokerError>;

    async fn ready(
        &self,
        order: OrderId,
        slot: SlotNumber,
        envelope: &Envelope,
    ) -> Result<(), BrokerError>;

    // the media type of each file the counterparty posted before, of those asked about
    async fn known(
        &self,
        files: &[Fingerprint],
    ) -> Result<BTreeMap<Fingerprint, String>, BrokerError>;

    // posts the counterparty's newest finding with the fingerprint again, files and all, as seen now
    async fn repeat(
        &self,
        order: OrderId,
        reservation: ReservationId,
        fingerprint: &Fingerprint,
        observed_at: OffsetDateTime,
    ) -> Result<Repeated, BrokerError>;

    async fn findings_since(&self, since: OffsetDateTime) -> Result<Vec<Finding>, BrokerError>;

    // the active orders the counterparty placed in service of orders it took
    async fn serving(&self) -> Result<Vec<Serving>, BrokerError>;

    // an order cancelled or over already is left as it is
    async fn cancel(&self, order: OrderId) -> Result<(), BrokerError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_item_of_one_counterparty_on_one_order_is_always_one_reservation() {
        let order = OrderId::new(Uuid::from_u128(1));
        let other = OrderId::new(Uuid::from_u128(2));
        let report = ReservationId::new(order, "openweb", "report");

        let reservations = [
            ReservationId::new(order, "openweb", "report"),
            ReservationId::new(order, "openweb", "market"),
            ReservationId::new(order, "youtube", "report"),
            ReservationId::new(other, "openweb", "report"),
        ];

        assert_eq!(
            reservations.map(|reservation| reservation == report),
            [true, false, false, false]
        );
    }
    #[test]
    fn a_title_is_put_on_one_line_and_cut_to_the_bytes_the_broker_takes_without_splitting_a_letter()
    {
        let at = OffsetDateTime::UNIX_EPOCH;

        let short = Envelope::new(at, "Market: baby car seat,\n 12 listings");
        let long = Envelope::new(at, &format!("Market: {}", "автолюлька ".repeat(40)));

        assert_eq!(short.title(), "Market: baby car seat, 12 listings");
        assert_eq!(long.title().len(), 300);
        assert_eq!(
            long.title(),
            format!("Market: {}…", "автолюлька ".repeat(13) + "автолюль")
        );
    }
}
