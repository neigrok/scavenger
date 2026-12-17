use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::finders::{Finder, FinderState};
use crate::findings::{Envelope, Finding, FindingPosted, StoredFile};
use crate::ids::{ClientId, FileName, InvalidFileName, LogId, OrderId, ScheduleId, Seq};
use crate::log::{Cursor, EventKind, EventPage, EventType, LoggedEvent, UnreadableEvent};
use crate::orders::{
    Answer, Answered, Content, Looked, NewOrder, Offer, Order, OrderEnd, OrderRead, OrderState,
    Summary,
};
use crate::port::{AsOf, Listed};
use crate::schedules::{Schedule, SchedulePhase, ScheduleState, ScheduleTerms};
use crate::slots::{Slot, SlotEnd, SlotState};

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
pub struct FinderIn {
    id: String,
    title: String,
    description: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    registered_at: OffsetDateTime,
    state: String,
}

#[derive(Serialize)]
pub struct RunOut {
    order: Uuid,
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

#[derive(Serialize)]
pub struct ScheduleTermsOut<'a> {
    template: &'a RawValue,
    cron: &'a str,
    active_for: &'a str,
}

#[derive(Deserialize)]
pub struct ScheduleIn {
    id: Uuid,
    seeker: String,
    template: Box<RawValue>,
    cron: String,
    active_for: String,
    state: String,
    current_order: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339::option")]
    next_fire_at: Option<OffsetDateTime>,
    last_error: Option<String>,
}

#[derive(Deserialize)]
pub struct ScheduleAsOfIn {
    schedule: ScheduleIn,
    events_seq: u64,
}

#[derive(Deserialize)]
pub struct OfferIn {
    order_id: Uuid,
    finder: String,
    answer: String,
    reason: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    offered_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    answered_at: Option<OffsetDateTime>,
    // an event written before finders said they had looked doesn't tell it
    #[serde(default, with = "time::serde::rfc3339::option")]
    looked_at: Option<OffsetDateTime>,
    missed: Option<String>,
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
pub struct SlotAsOfIn {
    slot: SlotIn,
    events_seq: u64,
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
    sha256: String,
    role: Option<String>,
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
    data: Box<RawValue>,
}

#[derive(Deserialize)]
pub struct OrderPublishedIn {
    order: OrderIn,
    audience: Vec<String>,
}

#[derive(Deserialize)]
pub struct OrderEndedIn {
    order_id: Uuid,
    state: String,
}

#[derive(Deserialize)]
pub struct SlotsReservedIn {
    order_id: Uuid,
    finder: String,
    numbers: Vec<u64>,
}

#[derive(Deserialize)]
pub struct SlotReleasedIn {
    order_id: Uuid,
    n: u64,
    finder: String,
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

impl<'a> From<&'a ScheduleTerms> for ScheduleTermsOut<'a> {
    fn from(terms: &'a ScheduleTerms) -> Self {
        Self {
            template: terms.template().json(),
            cron: terms.cron(),
            active_for: terms.active_for(),
        }
    }
}

impl TryFrom<FinderIn> for Finder {
    type Error = WireError;

    fn try_from(finder: FinderIn) -> Result<Self, WireError> {
        let Some(state) = FinderState::parsed(&finder.state) else {
            return Err(WireError::Inconsistent(format!(
                "finder {} has the state {:?}, not registered or unregistered",
                finder.id, finder.state
            )));
        };

        Ok(Finder::new(
            ClientId::new(finder.id),
            finder.title,
            finder.description,
            finder.registered_at,
            state,
        ))
    }
}

impl From<OrderId> for RunOut {
    fn from(order: OrderId) -> Self {
        Self {
            order: order.uuid(),
        }
    }
}

impl TryFrom<ScheduleIn> for Schedule {
    type Error = WireError;

    fn try_from(schedule: ScheduleIn) -> Result<Self, WireError> {
        let id = schedule.id;
        let Some(state) = ScheduleState::parsed(&schedule.state) else {
            return Err(WireError::Inconsistent(format!(
                "schedule {id} has the state {:?}, not running, paused or ended",
                schedule.state
            )));
        };
        let phase = match (state, schedule.next_fire_at) {
            (ScheduleState::Running, Some(next_fire_at)) => SchedulePhase::Running { next_fire_at },
            (ScheduleState::Paused, None) => SchedulePhase::Paused,
            (ScheduleState::Ended, None) => SchedulePhase::Ended,
            (ScheduleState::Running, None) => {
                return Err(WireError::Inconsistent(format!(
                    "schedule {id} is running but has no next_fire_at"
                )));
            }
            (ScheduleState::Paused | ScheduleState::Ended, Some(_)) => {
                return Err(WireError::Inconsistent(format!(
                    "schedule {id} is {} but has a next_fire_at",
                    state.name()
                )));
            }
        };
        let terms = ScheduleTerms::new(
            Content::new(schedule.template),
            schedule.cron,
            schedule.active_for,
        );

        Ok(Schedule::new(
            ScheduleId::new(id),
            ClientId::new(schedule.seeker),
            terms,
            phase,
            schedule.current_order.map(OrderId::new),
            schedule.last_error,
        ))
    }
}

impl TryFrom<ScheduleAsOfIn> for AsOf<Schedule> {
    type Error = WireError;

    fn try_from(read: ScheduleAsOfIn) -> Result<Self, WireError> {
        let schedule = Schedule::try_from(read.schedule)?;

        Ok(AsOf::new(schedule, Seq::new(read.events_seq)))
    }
}

impl TryFrom<SlotAsOfIn> for AsOf<Slot> {
    type Error = WireError;

    fn try_from(read: SlotAsOfIn) -> Result<Self, WireError> {
        let slot = Slot::try_from(read.slot)?;

        Ok(AsOf::new(slot, Seq::new(read.events_seq)))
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
        )
        .with_looked(offer.looked_at.map(|at| Looked::new(offer.missed, at))))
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

        match EventKind::try_from(&event) {
            Ok(kind) => LoggedEvent::new(seq, event.at, kind),
            Err(error) => {
                let unreadable = UnreadableEvent::new(event.kind, error.to_string());
                LoggedEvent::unreadable(seq, event.at, unreadable)
            }
        }
    }
}

impl TryFrom<&LoggedEventIn> for EventKind {
    type Error = WireError;

    fn try_from(event: &LoggedEventIn) -> Result<Self, WireError> {
        let Some(event_type) = EventType::parsed(&event.kind) else {
            return Err(WireError::Inconsistent(
                "this seeker doesn't know this type of event".to_string(),
            ));
        };
        let data = event.data.get();

        match event_type {
            EventType::FinderRegistered => {
                let finder: FinderIn = serde_json::from_str(data)?;
                Ok(EventKind::FinderRegistered(Finder::try_from(finder)?))
            }
            EventType::FinderUnregistered => {
                let finder: FinderIn = serde_json::from_str(data)?;
                Ok(EventKind::FinderUnregistered(Finder::try_from(finder)?))
            }
            EventType::OrderPublished => {
                let published: OrderPublishedIn = serde_json::from_str(data)?;
                Ok(EventKind::OrderPublished {
                    order: OrderId::new(published.order.id),
                    seeker: ClientId::new(published.order.seeker),
                    audience: published.audience.len(),
                })
            }
            EventType::OfferAnswered => {
                let offer: OfferIn = serde_json::from_str(data)?;
                let order = OrderId::new(offer.order_id);
                let offer = Offer::try_from(offer)?;
                let Some(answered) = offer.answered() else {
                    return Err(WireError::Inconsistent(format!(
                        "{}'s offer is answered with none",
                        offer.finder().as_str()
                    )));
                };
                Ok(EventKind::OfferAnswered {
                    order,
                    finder: offer.finder().clone(),
                    answer: answered.answer(),
                    reason: answered.reason().map(str::to_string),
                })
            }
            EventType::OfferLooked => {
                let offer: OfferIn = serde_json::from_str(data)?;

                Ok(EventKind::OfferLooked {
                    order: OrderId::new(offer.order_id),
                    finder: ClientId::new(offer.finder),
                    missed: offer.missed,
                })
            }
            EventType::OrderEnded => {
                let ended: OrderEndedIn = serde_json::from_str(data)?;
                let state = match OrderState::parsed(&ended.state) {
                    Some(OrderState::Expired) => OrderState::Expired,
                    Some(OrderState::Cancelled) => OrderState::Cancelled,
                    Some(OrderState::Active) | None => {
                        return Err(WireError::Inconsistent(format!(
                            "order {} ended with the state {:?}, not expired or cancelled",
                            ended.order_id, ended.state
                        )));
                    }
                };
                Ok(EventKind::OrderEnded {
                    order: OrderId::new(ended.order_id),
                    state,
                })
            }
            EventType::SlotsReserved => {
                let reserved: SlotsReservedIn = serde_json::from_str(data)?;
                Ok(EventKind::SlotsReserved {
                    order: OrderId::new(reserved.order_id),
                    finder: ClientId::new(reserved.finder),
                    numbers: reserved.numbers,
                })
            }
            EventType::FindingPosted => {
                let posted: FindingPostedIn = serde_json::from_str(data)?;
                Ok(EventKind::FindingPosted(FindingPosted::try_from(posted)?))
            }
            EventType::SlotReleased => {
                let released: SlotReleasedIn = serde_json::from_str(data)?;
                Ok(EventKind::SlotReleased {
                    order: OrderId::new(released.order_id),
                    n: released.n,
                    finder: ClientId::new(released.finder),
                })
            }
            EventType::ScheduleChanged => {
                let changed: ScheduleIn = serde_json::from_str(data)?;
                let schedule = Schedule::try_from(changed)?;
                Ok(EventKind::ScheduleChanged {
                    schedule: schedule.id(),
                    state: schedule.state(),
                })
            }
        }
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
            file.sha256,
            file.role,
        ))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn names_what_contradicts_a_slots_an_offers_or_a_schedules_state() {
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
                "order_id": "11111111-1111-1111-1111-111111111111",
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

        let schedule = |state: &str, next_fire_at: Option<&str>| {
            let schedule: ScheduleIn = serde_json::from_value(json!({
                "id": "44444444-4444-4444-4444-444444444444",
                "seeker": "john-seeker",
                "template": {"want": "Blue kettle"},
                "cron": "0 9 * * mon",
                "active_for": "P7D",
                "state": state,
                "current_order": null,
                "next_fire_at": next_fire_at,
                "last_error": null,
            }))
            .unwrap();
            Schedule::try_from(schedule)
                .map(|schedule| schedule.state().name())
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

        let schedules = [
            schedule("running", Some("2026-01-12T09:00:00Z")),
            schedule("paused", None),
            schedule("running", None),
            schedule("ended", Some("2026-01-12T09:00:00Z")),
            schedule("stopped", None),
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
        let schedule = "44444444-4444-4444-4444-444444444444";
        assert_eq!(
            schedules,
            [
                Ok("running"),
                Ok("paused"),
                Err(format!(
                    "schedule {schedule} is running but has no next_fire_at"
                )),
                Err(format!(
                    "schedule {schedule} is ended but has a next_fire_at"
                )),
                Err(format!(
                    "schedule {schedule} has the state \"stopped\", not running, paused or ended"
                )),
            ]
        );
    }

    #[test]
    fn reads_every_type_of_event_by_its_subject_and_names_what_it_cant_read() {
        let order = "11111111-1111-1111-1111-111111111111";
        let at = "2026-01-01T10:00:00Z";
        let finder = json!({
            "id": "finder-one",
            "title": "Big shop",
            "description": null,
            "registered_at": at,
            "state": "registered",
        });
        let schedule = json!({
            "id": "44444444-4444-4444-4444-444444444444",
            "seeker": "john-seeker",
            "template": {"want": "Blue kettle"},
            "cron": "0 9 * * mon",
            "active_for": "P7D",
            "state": "paused",
            "current_order": order,
            "next_fire_at": null,
            "last_error": null,
        });
        let logged = [
            ("finder.registered", finder.clone()),
            ("finder.unregistered", finder),
            (
                "order.published",
                json!({
                    "order": {
                        "id": order,
                        "seeker": "john-seeker",
                        "series": null,
                        "published_at": at,
                        "active_until": "2026-01-01T11:00:00Z",
                        "content": {"want": "Red bicycle"},
                        "state": "active",
                        "ended_at": null,
                    },
                    "audience": ["finder-one", "finder-two"],
                }),
            ),
            (
                "offer.answered",
                json!({
                    "order_id": order,
                    "finder": "finder-two",
                    "answer": "no",
                    "reason": "Only sells cars",
                    "offered_at": at,
                    "answered_at": "2026-01-01T10:01:00Z",
                    "findings": 0,
                    "slots_open": 0,
                }),
            ),
            (
                "offer.looked",
                json!({
                    "order_id": order,
                    "finder": "finder-one",
                    "answer": "yes",
                    "reason": null,
                    "offered_at": at,
                    "answered_at": "2026-01-01T10:01:00Z",
                    "looked_at": "2026-01-01T10:02:00Z",
                    "findings": 0,
                    "slots_open": 0,
                }),
            ),
            (
                "offer.looked",
                json!({
                    "order_id": order,
                    "finder": "finder-two",
                    "answer": "yes",
                    "reason": null,
                    "offered_at": at,
                    "answered_at": "2026-01-01T10:01:00Z",
                    "looked_at": "2026-01-01T10:02:00Z",
                    "missed": "Turned away",
                    "findings": 0,
                    "slots_open": 0,
                }),
            ),
            (
                "slots.reserved",
                json!({"order_id": order, "finder": "finder-one", "reservation": "r-1", "numbers": [1, 2]}),
            ),
            (
                "finding.posted",
                json!({
                    "order_id": order,
                    "n": 1,
                    "finder": "finder-one",
                    "seeker": "john-seeker",
                    "series": null,
                    "envelope": {"observed_at": at, "title": "Red bicycle, 1500", "url": null, "ref": null},
                    "files": [],
                }),
            ),
            (
                "slot.released",
                json!({"order_id": order, "n": 2, "finder": "finder-one"}),
            ),
            (
                "order.ended",
                json!({"order_id": order, "state": "cancelled", "ended_at": at, "summary": {}}),
            ),
            ("schedule.changed", schedule),
            (
                "order.ended",
                json!({"order_id": order, "state": "active", "ended_at": null, "summary": {}}),
            ),
            ("order.moved", json!({})),
        ];

        let read = logged.map(|(event_type, data)| {
            let event: LoggedEventIn = serde_json::from_value(json!({
                "seq": 7,
                "at": at,
                "type": event_type,
                "data": data,
            }))
            .unwrap();
            let event = LoggedEvent::from(event);
            match event.kind() {
                Ok(EventKind::FinderRegistered(finder)) => {
                    format!("{} registered as {}", finder.id().as_str(), finder.title())
                }
                Ok(EventKind::FinderUnregistered(finder)) => {
                    format!("{} unregistered", finder.id().as_str())
                }
                Ok(EventKind::OrderPublished {
                    order,
                    seeker,
                    audience,
                }) => {
                    format!(
                        "{} published {} to {audience}",
                        seeker.as_str(),
                        order.uuid()
                    )
                }
                Ok(EventKind::OfferAnswered {
                    order,
                    finder,
                    answer,
                    reason,
                }) => format!(
                    "{} answered {} to {}: {reason:?}",
                    finder.as_str(),
                    answer.name(),
                    order.uuid()
                ),
                Ok(EventKind::OfferLooked {
                    order,
                    finder,
                    missed,
                }) => {
                    format!(
                        "{} looked for {}, missing {missed:?}",
                        finder.as_str(),
                        order.uuid()
                    )
                }
                Ok(EventKind::OrderEnded { order, state }) => {
                    format!("{} ended {}", order.uuid(), state.name())
                }
                Ok(EventKind::SlotsReserved {
                    order,
                    finder,
                    numbers,
                }) => {
                    format!(
                        "{} reserved {numbers:?} of {}",
                        finder.as_str(),
                        order.uuid()
                    )
                }
                Ok(EventKind::FindingPosted(posted)) => {
                    let finding = posted.finding(event.seq());
                    format!(
                        "{} posted slot {} of {}: {}",
                        finding.holder().as_str(),
                        finding.n(),
                        finding.order_id().uuid(),
                        finding.envelope().title()
                    )
                }
                Ok(EventKind::SlotReleased { order, n, finder }) => {
                    format!("{} released slot {n} of {}", finder.as_str(), order.uuid())
                }
                Ok(EventKind::ScheduleChanged { schedule, state }) => {
                    format!("schedule {} {}", schedule.uuid(), state.name())
                }
                Err(unreadable) => format!(
                    "{} can't be read: {}",
                    unreadable.name(),
                    unreadable.reason()
                ),
            }
        });

        assert_eq!(
            read,
            [
                "finder-one registered as Big shop".to_string(),
                "finder-one unregistered".to_string(),
                format!("john-seeker published {order} to 2"),
                format!("finder-two answered no to {order}: Some(\"Only sells cars\")"),
                format!("finder-one looked for {order}, missing None"),
                format!("finder-two looked for {order}, missing Some(\"Turned away\")"),
                format!("finder-one reserved [1, 2] of {order}"),
                format!("finder-one posted slot 1 of {order}: Red bicycle, 1500"),
                format!("finder-one released slot 2 of {order}"),
                format!("{order} ended cancelled"),
                "schedule 44444444-4444-4444-4444-444444444444 paused".to_string(),
                format!(
                    "order.ended can't be read: order {order} ended with the state \"active\", not expired or cancelled"
                ),
                "order.moved can't be read: this seeker doesn't know this type of event"
                    .to_string(),
            ]
        );
    }
}
