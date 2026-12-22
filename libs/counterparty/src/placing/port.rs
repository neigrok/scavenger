use async_trait::async_trait;
use reqwest::StatusCode;
use reqwest::Url;

use crate::placing::counterparties::{Counterparty, CounterpartyState};
use crate::placing::findings::{FileDownload, Finding, FindingFilter};
use crate::placing::ids::{ClientId, FileName, LogId, OrderId, ScheduleId, Seq};
use crate::placing::log::{Cursor, EventPage};
use crate::placing::orders::{NewOrder, Order, OrderFilter, OrderRead, OrderState, Thread};
use crate::placing::schedules::{Schedule, ScheduleFilter, ScheduleTerms};
use crate::placing::slots::Slot;

#[async_trait]
pub trait Broker: Send + Sync {
    fn connection(&self) -> &Connection;

    async fn log_end(&self) -> Result<Cursor, BrokerError>;

    async fn events(&self, cursor: &Cursor, limit: usize) -> Result<EventPage, BrokerError>;

    async fn counterparties(
        &self,
        state: Option<CounterpartyState>,
        window: Window,
    ) -> Result<Listed<Counterparty>, BrokerError>;

    async fn findings(
        &self,
        filter: &FindingFilter,
        window: Window,
    ) -> Result<Listed<Finding>, BrokerError>;

    async fn orders(
        &self,
        filter: &OrderFilter,
        window: Window,
    ) -> Result<Listed<Order>, BrokerError>;

    async fn order(&self, order: OrderId) -> Result<OrderRead, BrokerError>;

    // the orders that serve none, in publishing order, each with every order below it
    async fn threads(
        &self,
        state: Option<OrderState>,
        window: Window,
    ) -> Result<Listed<Thread>, BrokerError>;

    // the whole thread an order is in, from the order at the top of the chain it serves
    async fn thread(&self, order: OrderId) -> Result<AsOf<Thread>, BrokerError>;

    async fn slots(&self, order: OrderId, window: Window) -> Result<Listed<Slot>, BrokerError>;

    async fn slot(&self, order: OrderId, n: u64) -> Result<AsOf<Slot>, BrokerError>;

    async fn schedules(
        &self,
        filter: &ScheduleFilter,
        window: Window,
    ) -> Result<Listed<Schedule>, BrokerError>;

    async fn schedule(&self, schedule: ScheduleId) -> Result<AsOf<Schedule>, BrokerError>;

    async fn save_schedule(
        &self,
        schedule: ScheduleId,
        terms: &ScheduleTerms,
    ) -> Result<AsOf<Schedule>, BrokerError>;

    async fn pause_schedule(&self, schedule: ScheduleId) -> Result<AsOf<Schedule>, BrokerError>;

    async fn resume_schedule(&self, schedule: ScheduleId) -> Result<AsOf<Schedule>, BrokerError>;

    async fn run_schedule(
        &self,
        schedule: ScheduleId,
        order: OrderId,
    ) -> Result<AsOf<Schedule>, BrokerError>;

    async fn end_schedule(&self, schedule: ScheduleId) -> Result<(), BrokerError>;

    async fn publish(&self, order: &NewOrder) -> Result<OrderRead, BrokerError>;

    async fn cancel(&self, order: OrderId) -> Result<OrderRead, BrokerError>;

    async fn file(
        &self,
        order: OrderId,
        n: u64,
        name: &FileName,
    ) -> Result<FileDownload, BrokerError>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connection {
    broker: Url,
    client: ClientId,
}

impl Connection {
    pub fn new(broker: Url, client: ClientId) -> Self {
        Self { broker, client }
    }

    pub fn broker(&self) -> &Url {
        &self.broker
    }

    pub fn client(&self) -> &ClientId {
        &self.client
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    offset: u64,
    limit: u64,
}

impl Window {
    pub fn new(offset: u64, limit: u64) -> Self {
        Self { offset, limit }
    }

    pub fn offset(self) -> u64 {
        self.offset
    }

    pub fn limit(self) -> u64 {
        self.limit
    }
}

pub struct AsOf<T> {
    value: T,
    events_seq: Seq,
}

impl<T> AsOf<T> {
    pub fn new(value: T, events_seq: Seq) -> Self {
        Self { value, events_seq }
    }

    pub fn value(&self) -> &T {
        &self.value
    }

    pub fn events_seq(&self) -> Seq {
        self.events_seq
    }
}

pub struct Listed<T> {
    items: Vec<T>,
    total: u64,
    events_seq: Seq,
}

impl<T> Listed<T> {
    pub fn new(items: Vec<T>, total: u64, events_seq: Seq) -> Self {
        Self {
            items,
            total,
            events_seq,
        }
    }

    pub fn items(&self) -> &[T] {
        &self.items
    }

    pub fn into_items(self) -> Vec<T> {
        self.items
    }

    pub fn total(&self) -> u64 {
        self.total
    }

    pub fn events_seq(&self) -> Seq {
        self.events_seq
    }
}

#[derive(Debug, thiserror::Error)]
pub enum BrokerError {
    #[error("the broker at {broker} can't be reached: {reason}")]
    Unreachable { broker: Url, reason: String },
    #[error("the broker refuses {}'s token", .client.as_str())]
    TokenRefused { client: ClientId },
    #[error("{code}: {message}")]
    Refused {
        status: StatusCode,
        code: String,
        message: String,
    },
    #[error(
        "the broker doesn't know this owner's cursor: its log {} ends at {}",
        .log_id.as_str(),
        .last_seq.value()
    )]
    CursorUnknown { last_seq: Seq, log_id: LogId },
    #[error("the broker's answer to {path} ({status}) can't be read: {reason}")]
    Unreadable {
        path: String,
        status: StatusCode,
        reason: String,
    },
}

impl BrokerError {
    pub fn is_refused_as(&self, refused_code: &str) -> bool {
        matches!(self, BrokerError::Refused { code, .. } if code == refused_code)
    }

    // the broker fails, not what it was asked: it is tried again once the broker is back
    pub fn is_outage(&self) -> bool {
        match self {
            BrokerError::Unreachable { .. } | BrokerError::TokenRefused { .. } => true,
            BrokerError::Refused { status, .. } => status.is_server_error(),
            BrokerError::CursorUnknown { .. } | BrokerError::Unreadable { .. } => false,
        }
    }
}
