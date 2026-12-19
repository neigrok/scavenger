use counterparty::placing::findings::FindingFilter;
use counterparty::placing::ids::{ClientId, FileName, LogId, OrderId, ScheduleId, Seq};
use counterparty::placing::log::Cursor;
use counterparty::placing::orders::OrderFilter;
use counterparty::placing::schedules::ScheduleFilter;

use crate::forms::answer_kind::AnswerKind;
use crate::views::log::EventFilter;

pub struct ListLink {
    path: String,
    pairs: Vec<(&'static str, String)>,
}

impl ListLink {
    pub fn new(path: String, pairs: Vec<(&'static str, String)>) -> Self {
        Self { path, pairs }
    }

    pub fn findings(filter: &FindingFilter) -> Self {
        Self::new("/".to_string(), filter.pairs())
    }

    pub fn orders(filter: &OrderFilter) -> Self {
        Self::new("/orders".to_string(), filter.pairs())
    }

    pub fn order_slots(order: OrderId) -> Self {
        Self::new(order_link(order), Vec::new())
    }

    pub fn log(filter: &EventFilter) -> Self {
        Self::new("/log".to_string(), filter.pairs())
    }

    pub fn schedules(filter: &ScheduleFilter) -> Self {
        Self::new("/schedules".to_string(), filter.pairs())
    }

    pub fn schedule_orders(schedule: ScheduleId) -> Self {
        Self::new(schedule_link(schedule), Vec::new())
    }

    pub fn page(&self, upto: Option<u64>) -> String {
        let upto = upto.map(|upto| ("upto", upto.to_string()));
        let query = form_urlencoded::Serializer::new(String::new())
            .extend_pairs(self.pairs.iter().chain(upto.iter()))
            .finish();
        if query.is_empty() {
            return self.path.clone();
        }

        format!("{}?{query}", self.path)
    }
}

pub fn live_findings_link(filter: &FindingFilter, since: Seq, log_id: &LogId) -> String {
    let mut pairs = filter.pairs();
    pairs.push(("since", since.value().to_string()));
    pairs.push(("log", log_id.as_str().to_string()));

    ListLink::new("/live/findings".to_string(), pairs).page(None)
}

pub fn live_log_link(filter: &EventFilter, end: &Cursor) -> String {
    let mut pairs = filter.pairs();
    pairs.push(("since", end.after().value().to_string()));
    pairs.push(("log", end.log_id().as_str().to_string()));

    ListLink::new("/live/log".to_string(), pairs).page(None)
}

pub fn counterparty_link(counterparty: &ClientId) -> String {
    ListLink::findings(&FindingFilter::by_counterparty(counterparty.clone())).page(None)
}

pub fn reference_link(reference: &str) -> String {
    ListLink::findings(&FindingFilter::by_reference(reference.to_string())).page(None)
}

pub fn owner_link(owner: &ClientId) -> String {
    ListLink::orders(&OrderFilter::by_owner(owner.clone())).page(None)
}

pub fn owner_schedules_link(owner: &ClientId) -> String {
    ListLink::schedules(&ScheduleFilter::by_owner(owner.clone())).page(None)
}

pub fn schedule_link(schedule: ScheduleId) -> String {
    format!("/schedules/{}", schedule.uuid())
}

pub fn new_schedule_link() -> String {
    "/schedules/new".to_string()
}

pub fn new_schedule_answering_link(kind: AnswerKind) -> String {
    format!("{}?answer={}", new_schedule_link(), kind.value())
}

pub fn make_schedule_link() -> String {
    "/schedules".to_string()
}

pub fn edit_schedule_link(schedule: ScheduleId) -> String {
    format!("/schedules/{}/edit", schedule.uuid())
}

pub fn pause_link(schedule: ScheduleId) -> String {
    format!("/schedules/{}/pause", schedule.uuid())
}

pub fn resume_link(schedule: ScheduleId) -> String {
    format!("/schedules/{}/resume", schedule.uuid())
}

pub fn end_link(schedule: ScheduleId) -> String {
    format!("/schedules/{}/end", schedule.uuid())
}

pub fn order_link(order: OrderId) -> String {
    format!("/orders/{}", order.uuid())
}

pub fn new_order_link() -> String {
    "/orders/new".to_string()
}

pub fn new_order_answering_link(kind: AnswerKind) -> String {
    format!("{}?answer={}", new_order_link(), kind.value())
}

pub fn publish_link() -> String {
    "/orders".to_string()
}

pub fn cancel_link(order: OrderId) -> String {
    format!("/orders/{}/cancel", order.uuid())
}

pub fn file_link(order: OrderId, n: u64, name: &FileName) -> String {
    format!("/files/{}/{n}/{}", order.uuid(), name.path())
}

#[cfg(test)]
mod tests {
    use counterparty::placing::orders::OrderState;
    use counterparty::placing::schedules::ScheduleState;
    use uuid::uuid;

    use super::*;

    #[test]
    fn links_carry_what_they_point_at_encoded() {
        let order = OrderId::new(uuid!("11111111-1111-1111-1111-111111111111"));
        let name = FileName::new("photos/front 1 & #2.jpg".to_string()).unwrap();
        let by_reference = FindingFilter::by_reference("red bike/42?".to_string());
        let cancelled_by_john = OrderFilter::new(
            Some(OrderState::Cancelled),
            Some(ClientId::new("john-doe".to_string())),
            None,
        );
        let schedule = ScheduleId::new(uuid!("44444444-4444-4444-4444-444444444444"));
        let paused_by_john = ScheduleFilter::new(
            Some(ScheduleState::Paused),
            Some(ClientId::new("john-doe".to_string())),
        );

        let links = [
            ListLink::findings(&FindingFilter::default()).page(None),
            counterparty_link(&ClientId::new("jane".to_string())),
            ListLink::findings(&by_reference).page(Some(40)),
            live_findings_link(
                &by_reference,
                Seq::new(500),
                &LogId::new("big-log".to_string()),
            ),
            ListLink::orders(&cancelled_by_john).page(Some(40)),
            order_link(order),
            ListLink::order_slots(order).page(Some(40)),
            file_link(order, 3, &name),
            ListLink::schedules(&paused_by_john).page(Some(40)),
            ListLink::schedule_orders(schedule).page(Some(40)),
        ];

        assert_eq!(
            links,
            [
                "/",
                "/?counterparty=jane",
                "/?ref=red+bike%2F42%3F&upto=40",
                "/live/findings?ref=red+bike%2F42%3F&since=500&log=big-log",
                "/orders?state=cancelled&owner=john-doe&upto=40",
                "/orders/11111111-1111-1111-1111-111111111111",
                "/orders/11111111-1111-1111-1111-111111111111?upto=40",
                "/files/11111111-1111-1111-1111-111111111111/3/photos/front%201%20%26%20%232.jpg",
                "/schedules?state=paused&owner=john-doe&upto=40",
                "/schedules/44444444-4444-4444-4444-444444444444?upto=40",
            ]
        );
    }
}
