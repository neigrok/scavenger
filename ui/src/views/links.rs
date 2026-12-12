use crate::broker::findings::FindingFilter;
use crate::broker::ids::{FileName, OrderId, Seq};

pub fn findings_link(filter: &FindingFilter, upto: Option<u64>) -> String {
    let mut query = form_urlencoded::Serializer::new(String::new());
    for (name, value) in filter.pairs() {
        query.append_pair(name, &value);
    }
    if let Some(upto) = upto {
        query.append_pair("upto", &upto.to_string());
    }

    let query = query.finish();
    if query.is_empty() {
        return "/".to_string();
    }

    format!("/?{query}")
}

pub fn live_findings_link(filter: &FindingFilter, since: Seq) -> String {
    let mut query = form_urlencoded::Serializer::new(String::new());
    for (name, value) in filter.pairs() {
        query.append_pair(name, &value);
    }
    query.append_pair("since", &since.value().to_string());

    format!("/live/findings?{}", query.finish())
}

pub fn order_link(order: OrderId) -> String {
    format!("/orders/{}", order.uuid())
}

pub fn file_link(order: OrderId, n: u64, name: &FileName) -> String {
    format!("/files/{}/{n}/{}", order.uuid(), name.path())
}

#[cfg(test)]
mod tests {
    use uuid::uuid;

    use super::*;
    use crate::broker::ids::ClientId;

    #[test]
    fn links_carry_what_they_point_at_encoded() {
        let order = OrderId::new(uuid!("11111111-1111-1111-1111-111111111111"));
        let name = FileName::new("photos/front 1 & #2.jpg".to_string()).unwrap();
        let by_finder = FindingFilter::by_finder(ClientId::new("finder-one".to_string()));
        let by_reference = FindingFilter::by_reference("red bike/42?".to_string());

        let links = [
            findings_link(&FindingFilter::default(), None),
            findings_link(&by_finder, Some(40)),
            findings_link(&by_reference, None),
            order_link(order),
            file_link(order, 3, &name),
        ];

        assert_eq!(
            links,
            [
                "/",
                "/?finder=finder-one&upto=40",
                "/?ref=red+bike%2F42%3F",
                "/orders/11111111-1111-1111-1111-111111111111",
                "/files/11111111-1111-1111-1111-111111111111/3/photos/front%201%20%26%20%232.jpg",
            ]
        );
    }
}
