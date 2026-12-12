use crate::broker::findings::FindingFilter;
use crate::broker::ids::{ClientId, FileName, LogId, OrderId, ScheduleId, Seq};
use crate::broker::orders::OrderFilter;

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

pub fn finder_link(finder: &ClientId) -> String {
    ListLink::findings(&FindingFilter::by_finder(finder.clone())).page(None)
}

pub fn reference_link(reference: &str) -> String {
    ListLink::findings(&FindingFilter::by_reference(reference.to_string())).page(None)
}

pub fn seeker_link(seeker: &ClientId) -> String {
    ListLink::orders(&OrderFilter::by_seeker(seeker.clone())).page(None)
}

pub fn series_link(series: ScheduleId) -> String {
    ListLink::orders(&OrderFilter::by_series(series)).page(None)
}

pub fn order_link(order: OrderId) -> String {
    format!("/orders/{}", order.uuid())
}

pub fn cancel_link(order: OrderId) -> String {
    format!("/orders/{}/cancel", order.uuid())
}

pub fn file_link(order: OrderId, n: u64, name: &FileName) -> String {
    format!("/files/{}/{n}/{}", order.uuid(), name.path())
}

#[cfg(test)]
mod tests {
    use uuid::uuid;

    use super::*;
    use crate::broker::orders::OrderState;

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

        let links = [
            ListLink::findings(&FindingFilter::default()).page(None),
            finder_link(&ClientId::new("finder-one".to_string())),
            ListLink::findings(&by_reference).page(Some(40)),
            live_findings_link(
                &by_reference,
                Seq::new(500),
                &LogId::new("big-log".to_string()),
            ),
            ListLink::orders(&cancelled_by_john).page(Some(40)),
            series_link(ScheduleId::new(uuid!(
                "44444444-4444-4444-4444-444444444444"
            ))),
            order_link(order),
            ListLink::order_slots(order).page(Some(40)),
            file_link(order, 3, &name),
        ];

        assert_eq!(
            links,
            [
                "/",
                "/?finder=finder-one",
                "/?ref=red+bike%2F42%3F&upto=40",
                "/live/findings?ref=red+bike%2F42%3F&since=500&log=big-log",
                "/orders?state=cancelled&seeker=john-doe&upto=40",
                "/orders?series=44444444-4444-4444-4444-444444444444",
                "/orders/11111111-1111-1111-1111-111111111111",
                "/orders/11111111-1111-1111-1111-111111111111?upto=40",
                "/files/11111111-1111-1111-1111-111111111111/3/photos/front%201%20%26%20%232.jpg",
            ]
        );
    }
}
