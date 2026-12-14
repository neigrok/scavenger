use finder_domain::answer::Answer;
use time::OffsetDateTime;
use tracing::{info, warn};

use crate::answers::Answers;
use crate::broker::{Broker, Event, Order, OrderId};
use crate::follower::Followed;
use crate::judge::Judge;
use crate::open_orders::{OpenOrders, Waiting};
use crate::orders::answer_order::AnswerOrder;
use crate::reservations::Reservations;

// what the broker says of the orders, taken into the open orders: an order offered is answered, and one
// that ended is dropped with the reservations it held. Each returns the orders it opened, for the finder to
// look for
pub struct FollowOrders<'a, Q> {
    broker: &'a dyn Broker,
    judge: &'a dyn Judge<Q>,
    answers: &'a dyn Answers<Q>,
    reservations: &'a Reservations,
}

impl<'a, Q: Send + Sync> FollowOrders<'a, Q> {
    pub fn new(
        broker: &'a dyn Broker,
        judge: &'a dyn Judge<Q>,
        answers: &'a dyn Answers<Q>,
        reservations: &'a Reservations,
    ) -> Self {
        Self {
            broker,
            judge,
            answers,
            reservations,
        }
    }

    pub async fn run(&self, orders: &mut OpenOrders<Q>, followed: Followed) -> Vec<OrderId> {
        match followed {
            Followed::Event(Event::Published(order)) => {
                self.take(orders, order).await.into_iter().collect()
            }
            Followed::Event(Event::Ended(order)) => {
                self.end(orders, order).await;

                Vec::new()
            }
            Followed::Registered(registered) => {
                for order in orders.withdrawn(registered.offers()) {
                    self.end(orders, order).await;
                }

                let mut opened = Vec::new();

                for order in orders.untaken(registered.offers()) {
                    opened.extend(self.read(orders, order).await);
                }

                opened
            }
        }
    }

    // what couldn't be taken is tried again, but for the orders that ended meanwhile
    pub async fn retry(&self, orders: &mut OpenOrders<Q>, now: OffsetDateTime) -> Vec<OrderId> {
        let mut opened = Vec::new();

        for waiting in orders.take_waiting(now) {
            match waiting {
                Waiting::Unread(order) => opened.extend(self.read(orders, order).await),
                Waiting::Unanswered(order) => opened.extend(self.take(orders, order).await),
            }
        }

        opened
    }

    async fn read(&self, orders: &mut OpenOrders<Q>, order: OrderId) -> Option<OrderId> {
        match self.broker.order(order).await {
            Ok(Some(offer)) => self.take(orders, offer).await,
            Ok(None) => None,
            Err(error) => {
                warn!(%error, %order, "the offer can't be read yet");
                orders.wait(Waiting::Unread(order));

                None
            }
        }
    }

    async fn take(&self, orders: &mut OpenOrders<Q>, order: Order) -> Option<OrderId> {
        let id = order.id();
        let answered = AnswerOrder::new(self.broker, self.judge, self.answers).run(&order).await;

        match answered {
            Ok(Answer::Yes { query, reason }) => {
                info!(order = %id, reason, "answered yes");
                orders.open(order, query);

                Some(id)
            }
            Ok(Answer::No { reason }) => {
                info!(order = %id, reason, "answered no");

                None
            }
            Err(error) => {
                warn!(%error, order = %id, "the order can't be answered yet");
                orders.wait(Waiting::Unanswered(order));

                None
            }
        }
    }

    async fn end(&self, orders: &mut OpenOrders<Q>, order: OrderId) {
        orders.end(order);
        self.reservations.forget(order).await;

        info!(%order, "the order ended");
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;
    use crate::broker::{Registered, ReservationId, Seq, Slot, SlotNumber, SlotState};
    use crate::testing::{FakeAnswers, FakeBroker, FakeJudge, order};

    #[tokio::test]
    async fn an_order_answered_yes_is_opened_and_dropped_with_its_reservations_once_it_ends() {
        let broker = FakeBroker::new();
        let judge = FakeJudge::new();
        let answers = FakeAnswers::new();
        let reservations = Reservations::new();
        let mut orders = OpenOrders::new();
        let sofa = order(1, "a sofa");
        let reservation = ReservationId::new(sofa.id(), "big sofa");

        reservations.take(sofa.id(), reservation).await;
        broker.slots.lock().await.push((
            sofa.id(),
            Slot::new(SlotNumber::new(1), reservation, SlotState::Ready),
        ));

        let action = FollowOrders::new(&broker, &judge, &answers, &reservations);

        let opened = action.run(&mut orders, Followed::Event(Event::Published(sofa.clone()))).await;
        let open = orders.all().map(|open| open.query().clone()).collect::<Vec<_>>();

        assert_eq!(opened, [sofa.id()]);
        assert_eq!(open, ["a sofa"]);

        action.run(&mut orders, Followed::Event(Event::Ended(sofa.id()))).await;
        broker.slots.lock().await.clear();

        assert!(orders.is_empty());
        assert!(!reservations.holds(&broker, sofa.id(), reservation).await.unwrap());
    }

    #[tokio::test]
    async fn a_registration_ends_what_is_no_longer_offered_and_takes_what_is() {
        let broker = FakeBroker::new();
        let judge = FakeJudge::new();
        let answers = FakeAnswers::new();
        let reservations = Reservations::new();
        let mut orders = OpenOrders::new();
        let sofa = order(1, "a sofa");
        let lamp = order(2, "a lamp");
        let chair = order(3, "a chair");

        broker.orders.lock().await.extend([(lamp.id(), lamp.clone()), (chair.id(), chair.clone())]);

        let action = FollowOrders::new(&broker, &judge, &answers, &reservations);

        action.run(&mut orders, Followed::Event(Event::Published(sofa.clone()))).await;
        action.run(&mut orders, Followed::Event(Event::Published(lamp.clone()))).await;

        let registered = Registered::new(Seq::new(7), vec![lamp.id(), chair.id()]);
        let opened = action.run(&mut orders, Followed::Registered(registered)).await;
        let open = orders.all().map(|open| open.query().clone()).collect::<Vec<_>>();

        assert_eq!(opened, [chair.id()]);
        assert_eq!(open, ["a lamp", "a chair"]);
        assert_eq!(
            *judge.judged.lock().await,
            [sofa.id(), lamp.id(), chair.id()]
        );
    }

    #[tokio::test]
    async fn an_order_that_cant_be_answered_waits_until_it_is_or_it_ends() {
        let broker = FakeBroker::new();
        let judge = FakeJudge::new();
        let answers = FakeAnswers::new();
        let reservations = Reservations::new();
        let mut orders = OpenOrders::new();
        let sofa = order(1, "a sofa");
        let lamp = Order::new(
            OrderId::new(Uuid::from_u128(2)),
            "a lamp",
            None,
            datetime!(2026-12-11 12:00 UTC),
            datetime!(2026-12-13 12:00 UTC),
        );

        *judge.failing.lock().await = true;

        let action = FollowOrders::new(&broker, &judge, &answers, &reservations);

        action.run(&mut orders, Followed::Event(Event::Published(sofa.clone()))).await;
        action.run(&mut orders, Followed::Event(Event::Published(lamp))).await;

        assert_eq!(orders.waiting_len(), 2);

        *judge.failing.lock().await = false;

        let opened = action.retry(&mut orders, datetime!(2026-12-13 13:00 UTC)).await;

        assert_eq!(opened, [sofa.id()]);
        assert_eq!(orders.waiting_len(), 0);
        assert_eq!(orders.len(), 1);
    }
}
