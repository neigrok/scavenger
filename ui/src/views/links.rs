use crate::broker::findings::FindingFilter;
use crate::broker::ids::{ClientId, FileName, LogId, OrderId, ScheduleId, Seq};
use crate::broker::orders::OrderFilter;
use crate::views::pager::Paged;

pub fn link(path: &str, pairs: &[(&'static str, String)]) -> String {
    let query = form_urlencoded::Serializer::new(String::new()).extend_pairs(pairs).finish();
    if query.is_empty() {
        return path.to_string();
    }

    format!("{path}?{query}")
}

impl Paged for FindingFilter {
    fn page_link(&self, upto: Option<u64>) -> String {
        let mut pairs = self.pairs();
        pairs.extend(upto.map(|upto| ("upto", upto.to_string())));

        link("/", &pairs)
    }
}

impl Paged for OrderFilter {
    fn page_link(&self, upto: Option<u64>) -> String {
        let mut pairs = self.pairs();
        pairs.extend(upto.map(|upto| ("upto", upto.to_string())));

        link("/orders", &pairs)
    }
}

impl Paged for OrderId {
    fn page_link(&self, upto: Option<u64>) -> String {
        let pairs: Vec<_> = upto.map(|upto| ("upto", upto.to_string())).into_iter().collect();

        link(&format!("/orders/{}", self.uuid()), &pairs)
    }
}

pub fn live_findings_link(filter: &FindingFilter, since: Seq, log_id: Option<&LogId>) -> String {
    let mut pairs = filter.pairs();
    pairs.push(("since", since.value().to_string()));
    pairs.extend(log_id.map(|log_id| ("log", log_id.as_str().to_string())));

    link("/live/findings", &pairs)
}

pub fn finder_link(finder: &ClientId) -> String {
    FindingFilter::by_finder(finder.clone()).page_link(None)
}

pub fn seeker_link(seeker: &ClientId) -> String {
    OrderFilter::by_seeker(seeker.clone()).page_link(None)
}

pub fn series_link(series: ScheduleId) -> String {
    OrderFilter::by_series(series).page_link(None)
}

pub fn order_link(order: OrderId) -> String {
    order.page_link(None)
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
            FindingFilter::default().page_link(None),
            finder_link(&ClientId::new("finder-one".to_string())),
            by_reference.page_link(Some(40)),
            live_findings_link(
                &by_reference,
                Seq::new(500),
                Some(&LogId::new("big-log".to_string())),
            ),
            cancelled_by_john.page_link(Some(40)),
            series_link(ScheduleId::new(uuid!(
                "44444444-4444-4444-4444-444444444444"
            ))),
            order_link(order),
            order.page_link(Some(40)),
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
