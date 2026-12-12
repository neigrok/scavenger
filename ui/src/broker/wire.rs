use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::broker::findings::{Envelope, Finding, FindingPosted, StoredFile};
use crate::broker::ids::{ClientId, FileName, InvalidFileName, LogId, OrderId, ScheduleId, Seq};
use crate::broker::log::{Cursor, EventKind, EventPage, LoggedEvent};
use crate::broker::orders::{
    Answer, Answered, Content, NewOrder, Offer, Order, OrderEnd, OrderRead, OrderState, Summary,
};
use crate::broker::port::Listed;
use crate::broker::slots::{Slot, SlotEnd, SlotState};

#[derive(Debug, thiserror::Error)]
pub enum WireError {
    #[error(transparent)]
    FileName(#[from] InvalidFileName),
    #[error(transparent)]
    Data(#[from] serde_json::Error),
    #[error("{0}")]
    Inconsistent(String),
}

#[derive(Serialize)]
pub struct NewOrderOut<'a> {
    id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    active_until: OffsetDateTime,
    content: &'a RawValue,
}

impl<'a> From<&'a NewOrder> for NewOrderOut<'a> {
    fn from(order: &'a NewOrder) -> Self {
        Self {
            id: order.id().uuid(),
            active_until: order.active_until(),
            content: order.content().json(),
        }
    }
}

#[derive(Deserialize)]
pub struct RefusalIn {
    pub error: String,
    pub message: String,
    pub last_seq: Option<u64>,
    pub log_id: Option<String>,
}

#[derive(Deserialize)]
pub struct ListedIn<T> {
    items: Vec<T>,
    total: u64,
    events_seq: u64,
}

#[derive(Deserialize)]
pub struct OrderIn {
    id: Uuid,
    seeker: String,
    series: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    published_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    active_until: OffsetDateTime,
    content: Box<RawValue>,
    state: String,
    #[serde(with = "time::serde::rfc3339::option")]
    ended_at: Option<OffsetDateTime>,
}

#[derive(Deserialize)]
pub struct OrderReadIn {
    order: OrderIn,
    offers: Vec<OfferIn>,
    summary: SummaryIn,
    events_seq: u64,
}

#[derive(Deserialize)]
pub struct OfferIn {
    finder: String,
    answer: String,
    reason: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    offered_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    answered_at: Option<OffsetDateTime>,
    findings: u64,
    slots_open: u64,
}

#[derive(Deserialize)]
pub struct SummaryIn {
    answers: AnswersIn,
    findings: u64,
    slots_open: u64,
}

#[derive(Deserialize)]
pub struct AnswersIn {
    yes: u64,
    no: u64,
    none: u64,
}

#[derive(Deserialize)]
pub struct SlotIn {
    order_id: Uuid,
    n: u64,
    holder: String,
    state: String,
    files: Vec<StoredFileIn>,
    #[serde(with = "time::serde::rfc3339")]
    reserved_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    closed_at: Option<OffsetDateTime>,
    envelope: Option<EnvelopeIn>,
    posted_seq: Option<u64>,
}

#[derive(Deserialize)]
pub struct EnvelopeIn {
    #[serde(with = "time::serde::rfc3339")]
    observed_at: OffsetDateTime,
    title: String,
    url: Option<String>,
    #[serde(rename = "ref")]
    reference: Option<String>,
}

#[derive(Deserialize)]
pub struct StoredFileIn {
    name: String,
    media_type: String,
    size: u64,
}

#[derive(Deserialize)]
pub struct EventPageIn {
    events: Vec<LoggedEventIn>,
    next_after: u64,
    log_id: String,
}

#[derive(Deserialize)]
pub struct LoggedEventIn {
    seq: u64,
    #[serde(with = "time::serde::rfc3339")]
    at: OffsetDateTime,
    #[serde(rename = "type")]
    kind: String,
    data: serde_json::Value,
}

#[derive(Deserialize)]
pub struct FindingPostedIn {
    order_id: Uuid,
    n: u64,
    finder: String,
    series: Option<Uuid>,
    envelope: EnvelopeIn,
    files: Vec<StoredFileIn>,
}

impl<T, In> TryFrom<ListedIn<In>> for Listed<T>
where
    T: TryFrom<In, Error = WireError>,
{
    type Error = WireError;

    fn try_from(listed: ListedIn<In>) -> Result<Self, WireError> {
        let items = listed.items.into_iter().map(T::try_from).collect::<Result<_, _>>()?;

        Ok(Listed::new(
            items,
            listed.total,
            Seq::new(listed.events_seq),
        ))
    }
}

impl TryFrom<OrderIn> for Order {
    type Error = WireError;

    fn try_from(order: OrderIn) -> Result<Self, WireError> {
        let Some(state) = OrderState::parsed(&order.state) else {
            return Err(WireError::Inconsistent(format!(
                "order {} has the state {:?}, not active, expired or cancelled",
                order.id, order.state
            )));
        };
        let end = match (state, order.ended_at) {
            (OrderState::Active, None) => None,
            (OrderState::Expired | OrderState::Cancelled, Some(at)) => OrderEnd::new(state, at),
            (OrderState::Active, Some(at)) => {
                return Err(WireError::Inconsistent(format!(
                    "order {} is active but ended at {at}",
                    order.id
                )));
            }
            (OrderState::Expired | OrderState::Cancelled, None) => {
                return Err(WireError::Inconsistent(format!(
                    "order {} is {} without an ended_at",
                    order.id,
                    state.name()
                )));
            }
        };

        Ok(Order::new(
            OrderId::new(order.id),
            ClientId::new(order.seeker),
            order.series.map(ScheduleId::new),
            order.published_at,
            order.active_until,
            Content::new(order.content),
            end,
        ))
    }
}

impl TryFrom<OrderReadIn> for OrderRead {
    type Error = WireError;

    fn try_from(read: OrderReadIn) -> Result<Self, WireError> {
        let order = Order::try_from(read.order)?;
        let offers = read.offers.into_iter().map(Offer::try_from).collect::<Result<_, _>>()?;
        let summary = Summary::new(
            read.summary.answers.yes,
            read.summary.answers.no,
            read.summary.answers.none,
            read.summary.findings,
            read.summary.slots_open,
        );

        Ok(OrderRead::new(
            order,
            offers,
            summary,
            Seq::new(read.events_seq),
        ))
    }
}

impl TryFrom<OfferIn> for Offer {
    type Error = WireError;

    fn try_from(offer: OfferIn) -> Result<Self, WireError> {
        let inconsistent = |what: &str| {
            WireError::Inconsistent(format!(
                "{}'s offer has the answer {:?} {what}",
                offer.finder, offer.answer
            ))
        };

        let answered = match (offer.answer.as_str(), offer.answered_at, &offer.reason) {
            ("none", None, None) => None,
            ("yes", Some(at), _) => Some(Answered::new(Answer::Yes, offer.reason.clone(), at)),
            ("no", Some(at), _) => Some(Answered::new(Answer::No, offer.reason.clone(), at)),
            ("none", Some(_), _) => return Err(inconsistent("with an answered_at")),
            ("none", None, Some(_)) => return Err(inconsistent("with a reason")),
            ("yes" | "no", None, _) => return Err(inconsistent("without an answered_at")),
            (_, _, _) => return Err(inconsistent("that isn't yes, no or none")),
        };

        Ok(Offer::new(
            ClientId::new(offer.finder),
            offer.offered_at,
            answered,
            offer.findings,
            offer.slots_open,
        ))
    }
}

impl TryFrom<SlotIn> for Slot {
    type Error = WireError;

    fn try_from(slot: SlotIn) -> Result<Self, WireError> {
        let order_id = slot.order_id;
        let n = slot.n;
        let Some(state) = SlotState::parsed(&slot.state) else {
            return Err(WireError::Inconsistent(format!(
                "slot {n} of order {order_id} has the state {:?}, not open, ready, released or expired",
                slot.state
            )));
        };

        let end = match (state, slot.closed_at, slot.envelope, slot.posted_seq) {
            (SlotState::Open, None, None, None) => None,
            (SlotState::Ready, Some(at), Some(envelope), Some(posted_seq)) => {
                Some(SlotEnd::Ready {
                    at,
                    envelope: Envelope::from(envelope),
                    posted_seq: Seq::new(posted_seq),
                })
            }
            (SlotState::Released, Some(at), None, None) => Some(SlotEnd::Released { at }),
            (SlotState::Expired, Some(at), None, None) => Some(SlotEnd::Expired { at }),
            (state, closed_at, envelope, posted_seq) => {
                let fields = [
                    ("closed_at", closed_at.is_some(), state != SlotState::Open),
                    ("envelope", envelope.is_some(), state == SlotState::Ready),
                    (
                        "posted_seq",
                        posted_seq.is_some(),
                        state == SlotState::Ready,
                    ),
                ];
                let contradictions: Vec<_> = fields
                    .iter()
                    .filter(|(_, present, wanted)| present != wanted)
                    .map(|(field, present, _)| match present {
                        true => format!("has a {field}"),
                        false => format!("has no {field}"),
                    })
                    .collect();
                return Err(WireError::Inconsistent(format!(
                    "slot {n} of order {order_id} is {} but {}",
                    state.name(),
                    contradictions.join(" and ")
                )));
            }
        };
        let files = slot.files.into_iter().map(StoredFile::try_from).collect::<Result<_, _>>()?;

        Ok(Slot::new(
            OrderId::new(order_id),
            n,
            ClientId::new(slot.holder),
            files,
            slot.reserved_at,
            end,
        ))
    }
}

impl TryFrom<SlotIn> for Finding {
    type Error = WireError;

    fn try_from(slot: SlotIn) -> Result<Self, WireError> {
        let slot = Slot::try_from(slot)?;

        slot.finding().ok_or_else(|| {
            WireError::Inconsistent(format!(
                "slot {} is listed as a finding but is {}",
                slot.n(),
                slot.state().name()
            ))
        })
    }
}

impl From<EventPageIn> for EventPage {
    fn from(page: EventPageIn) -> Self {
        let events = page.events.into_iter().map(LoggedEvent::from).collect();
        let cursor = Cursor::new(Seq::new(page.next_after), LogId::new(page.log_id));

        EventPage::new(events, cursor)
    }
}

impl From<LoggedEventIn> for LoggedEvent {
    fn from(event: LoggedEventIn) -> Self {
        let seq = Seq::new(event.seq);
        if event.kind != "finding.posted" {
            return LoggedEvent::new(seq, event.at, EventKind::Other(event.kind));
        }

        let posted = serde_json::from_value::<FindingPostedIn>(event.data)
            .map_err(WireError::from)
            .and_then(FindingPosted::try_from);
        let kind = match posted {
            Ok(posted) => EventKind::FindingPosted(posted),
            Err(error) => EventKind::Unreadable {
                name: event.kind,
                reason: error.to_string(),
            },
        };
        LoggedEvent::new(seq, event.at, kind)
    }
}

impl TryFrom<FindingPostedIn> for FindingPosted {
    type Error = WireError;

    fn try_from(posted: FindingPostedIn) -> Result<Self, WireError> {
        let files = posted.files.into_iter().map(StoredFile::try_from).collect::<Result<_, _>>()?;

        Ok(FindingPosted::new(
            OrderId::new(posted.order_id),
            posted.n,
            ClientId::new(posted.finder),
            posted.series.map(ScheduleId::new),
            Envelope::from(posted.envelope),
            files,
        ))
    }
}

impl From<EnvelopeIn> for Envelope {
    fn from(envelope: EnvelopeIn) -> Self {
        Envelope::new(
            envelope.observed_at,
            envelope.title,
            envelope.url,
            envelope.reference,
        )
    }
}

impl TryFrom<StoredFileIn> for StoredFile {
    type Error = WireError;

    fn try_from(file: StoredFileIn) -> Result<Self, WireError> {
        Ok(StoredFile::new(
            FileName::new(file.name)?,
            file.media_type,
            file.size,
        ))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn names_what_contradicts_a_slots_or_an_offers_state() {
        let slot = |state: &str, closed_at: Option<&str>, posted_seq: Option<u64>| {
            let slot: SlotIn = serde_json::from_value(json!({
                "order_id": "11111111-1111-1111-1111-111111111111",
                "n": 3,
                "holder": "finder-one",
                "state": state,
                "files": [],
                "reserved_at": "2026-01-01T10:00:00Z",
                "closed_at": closed_at,
                "envelope": null,
                "posted_seq": posted_seq,
            }))
            .unwrap();
            Slot::try_from(slot).map(|slot| slot.state().name()).map_err(|error| error.to_string())
        };
        let offer = |answer: &str, answered_at: Option<&str>, reason: Option<&str>| {
            let offer: OfferIn = serde_json::from_value(json!({
                "finder": "finder-one",
                "answer": answer,
                "reason": reason,
                "offered_at": "2026-01-01T10:00:00Z",
                "answered_at": answered_at,
                "findings": 0,
                "slots_open": 0,
            }))
            .unwrap();
            Offer::try_from(offer)
                .map(|offer| offer.answered().map(|answered| answered.answer().name()))
                .map_err(|error| error.to_string())
        };

        let slots = [
            slot("released", Some("2026-01-01T10:05:00Z"), None),
            slot("open", Some("2026-01-01T10:05:00Z"), None),
            slot("ready", Some("2026-01-01T10:05:00Z"), None),
            slot("lost", None, None),
        ];
        let offers = [
            offer("no", Some("2026-01-01T10:01:00Z"), Some("Only sells cars")),
            offer("none", None, None),
            offer("none", Some("2026-01-01T10:01:00Z"), None),
            offer("yes", None, None),
            offer("maybe", None, None),
        ];

        let order = "11111111-1111-1111-1111-111111111111";
        assert_eq!(
            slots,
            [
                Ok("released"),
                Err(format!(
                    "slot 3 of order {order} is open but has a closed_at"
                )),
                Err(format!(
                    "slot 3 of order {order} is ready but has no envelope and has no posted_seq"
                )),
                Err(format!(
                    "slot 3 of order {order} has the state \"lost\", not open, ready, released or expired"
                )),
            ]
        );
        assert_eq!(
            offers,
            [
                Ok(Some("no")),
                Ok(None),
                Err("finder-one's offer has the answer \"none\" with an answered_at".to_string()),
                Err("finder-one's offer has the answer \"yes\" without an answered_at".to_string()),
                Err(
                    "finder-one's offer has the answer \"maybe\" that isn't yes, no or none"
                        .to_string()
                ),
            ]
        );
    }
}
