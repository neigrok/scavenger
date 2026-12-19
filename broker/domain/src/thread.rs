use std::collections::HashMap;

use crate::order::{Order, OrderId};

// an order, and the orders placed to serve it, each with the ones serving it in turn, down the chain
#[derive(Clone, Debug)]
pub struct Thread {
    order: Order,
    serving: Vec<Thread>,
}

// the orders below some threads' starters, by the order each serves
struct Below(HashMap<OrderId, Vec<Order>>);

impl Thread {
    // a starter with every order below it, each under the one it serves, in the order they were placed
    pub fn new(starter: Order, below: Vec<Order>) -> Self {
        let mut below = Below::new(below);

        below.thread(starter)
    }

    // each starter with the orders below it; an order that serves none of them, nor any below them, has no place
    pub fn all(starters: Vec<Order>, below: Vec<Order>) -> Vec<Self> {
        let mut below = Below::new(below);

        starters.into_iter().map(|starter| below.thread(starter)).collect()
    }

    pub fn order(&self) -> &Order {
        &self.order
    }

    pub fn serving(&self) -> &[Thread] {
        &self.serving
    }
}

impl Below {
    fn new(orders: Vec<Order>) -> Self {
        let mut by_served: HashMap<OrderId, Vec<Order>> = HashMap::new();

        for order in orders {
            let Some(served) = order.serves() else {
                continue;
            };

            by_served.entry(served).or_default().push(order);
        }

        Self(by_served)
    }

    fn thread(&mut self, order: Order) -> Thread {
        let serving = self.0.remove(&order.id()).unwrap_or_default();
        let serving = serving.into_iter().map(|order| self.thread(order)).collect();

        Thread { order, serving }
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;
    use crate::client::ClientId;
    use crate::order::{Content, OrderTerms, SlotNumber};

    fn order(n: u128, serves: Option<u128>) -> Order {
        let content = Content::new(
            r#"{"want":"Camry"}"#.to_string(),
            r#"{"want":"Camry"}"#.to_string(),
        );

        Order::new(
            OrderId::new(Uuid::from_u128(n)),
            ClientId::new("john".to_string()),
            datetime!(2026-01-01 9:00 UTC),
            OrderTerms::new(datetime!(2026-01-01 10:00 UTC), content),
            None,
            SlotNumber::new(1),
            Vec::new(),
        )
        .with_serves(serves.map(|served| OrderId::new(Uuid::from_u128(served))))
    }

    fn drawn(thread: &Thread) -> String {
        let n = thread.order().id().value().as_u128();
        let serving = thread.serving().iter().map(drawn).collect::<Vec<_>>();

        match serving.is_empty() {
            true => n.to_string(),
            false => format!("{n}({})", serving.join(" ")),
        }
    }

    #[test]
    fn each_order_lands_under_the_one_it_serves_in_the_order_placed_and_a_stray_one_nowhere() {
        let starters = vec![order(1, None), order(2, None)];
        let below = vec![
            order(3, Some(1)),
            order(4, Some(1)),
            order(5, Some(3)),
            order(6, Some(2)),
            order(7, Some(99)),
        ];

        let threads = Thread::all(starters, below);

        assert_eq!(
            threads.iter().map(drawn).collect::<Vec<_>>(),
            ["1(3(5) 4)", "2(6)"]
        );
    }
}
