use crate::broker::{FileName, FindingFilter, OrderId};

pub fn findings_link(filter: &FindingFilter, upto: Option<u64>) -> String {
    let mut query = form_urlencoded::Serializer::new(String::new());
    query.extend_pairs(filter.pairs());
    if let Some(upto) = upto {
        query.append_pair("upto", &upto.to_string());
    }

    let query = query.finish();
    if query.is_empty() {
        return "/".to_string();
    }

    format!("/?{query}")
}

pub fn order_link(order: &OrderId) -> String {
    format!("/orders/{}", order.path_segment())
}

pub fn file_link(order: &OrderId, n: u64, name: &FileName) -> String {
    format!("/files/{}/{n}/{}", order.path_segment(), name.path())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::broker::ClientId;

    #[test]
    fn links_carry_what_they_point_at_encoded() {
        let order = OrderId::new("11111111-1111-1111-1111-111111111111".to_string());
        let name = FileName::new("photos/front 1 & #2.jpg".to_string());
        let by_finder = FindingFilter::by_finder(ClientId::new("finder-one".to_string()));
        let by_reference = FindingFilter::by_reference("red bike/42?".to_string());

        let links = [
            findings_link(&FindingFilter::default(), None),
            findings_link(&by_finder, Some(40)),
            findings_link(&by_reference, None),
            order_link(&order),
            file_link(&order, 3, &name),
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
