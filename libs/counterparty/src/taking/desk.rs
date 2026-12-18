use std::collections::BTreeMap;
use std::time::Duration;

use counterparty_domain::answer::Answer;
use futures_util::StreamExt;
use futures_util::future::{AbortHandle, abortable};
use futures_util::stream::FuturesUnordered;
use time::OffsetDateTime;
use tokio::sync::mpsc;
use tracing::{info, warn};

use crate::taking::answers::Answers;
use crate::taking::broker::{Broker, BrokerError, Event, OrderId};
use crate::taking::courier::Courier;
use crate::taking::follower::{Followed, Follower};
use crate::taking::judge::Judge;
use crate::taking::look::{Again, Look, LookError};
use crate::taking::open_orders::{OpenOrder, OpenOrders};
use crate::taking::orders::answer_order::{AnswerOrder, AnswerOrderError};

// takes every order offered and sees each through on its own, side by side with the rest: it is answered, looked for,
// and looked for again until it ends. No order waits for another, and one that ends is dropped wherever it stands, with
// the orders the counterparty placed in its service
pub struct Desk<'a, Q, S> {
    broker: &'a dyn Broker,
    judge: &'a dyn Judge<Q>,
    answers: &'a dyn Answers<Q>,
    look: &'a dyn Look<Q, S>,
    orders: &'a OpenOrders<Q>,
}

impl<'a, Q: Send + Sync, S: Default + Send> Desk<'a, Q, S> {
    pub fn new(
        broker: &'a dyn Broker,
        judge: &'a dyn Judge<Q>,
        answers: &'a dyn Answers<Q>,
        look: &'a dyn Look<Q, S>,
        orders: &'a OpenOrders<Q>,
    ) -> Self {
        Self {
            broker,
            judge,
            answers,
            look,
            orders,
        }
    }

    pub async fn run(&self) {
        let (followed, inbox) = mpsc::channel(64);

        tokio::join!(Follower::new(self.broker).run(followed), self.keep(inbox));
    }

    async fn keep(&self, mut inbox: mpsc::Receiver<Followed>) {
        let mut under_way = FuturesUnordered::new();
        let mut ending = FuturesUnordered::new();
        let mut handles = BTreeMap::<OrderId, AbortHandle>::new();

        loop {
            let followed = tokio::select! {
                followed = inbox.recv() => followed,
                Some(seen_through) = under_way.next() => {
                    // one that was dropped is forgotten already
                    if let Ok(order) = seen_through {
                        handles.remove(&order);
                        self.orders.end(order);
                    }

                    continue;
                }
                Some(()) = ending.next() => continue,
            };

            let (offered, ended, registered) = match followed {
                None => return,
                Some(Followed::Event(Event::Published(order))) => (vec![order], Vec::new(), false),
                Some(Followed::Event(Event::Ended(order))) => (Vec::new(), vec![order], false),
                // the orders no longer offered ended while nobody listened
                Some(Followed::Registered(registered)) => {
                    let ended = handles
                        .keys()
                        .filter(|order| !registered.offers().contains(order))
                        .copied()
                        .collect();

                    (registered.offers().to_vec(), ended, true)
                }
            };

            let mut dropped = false;
            for order in ended {
                if let Some(handle) = handles.remove(&order) {
                    handle.abort();
                    self.orders.end(order);
                    dropped = true;

                    info!(%order, "the order ended");
                }
            }

            for order in offered {
                if handles.contains_key(&order) {
                    continue;
                }

                let (seen_through, handle) = abortable(self.see_through(order));

                self.orders.offer(order);
                handles.insert(order, handle);
                under_way.push(seen_through);
            }

            // once an order is dropped, and at each registration for the ends missed while nobody listened
            if dropped || registered {
                ending.push(self.end_serving());
            }
        }
    }

    // ends what the counterparty placed in service of an order it no longer holds: that order is over. Tried until the
    // broker has it, since nobody else ends it
    async fn end_serving(&self) {
        let mut patience = Patience::new();

        loop {
            let ended = async {
                let serving = self.broker.serving().await?;

                for placed in serving.iter().filter(|placed| !self.orders.holds(placed.serves())) {
                    self.broker.cancel(placed.order()).await?;

                    info!(order = %placed.order(), serves = %placed.serves(), "cancelled with the order it serves");
                }

                Ok::<_, BrokerError>(())
            }
            .await;

            let Err(error) = ended else {
                return;
            };

            warn!(%error, "what the counterparty placed for an ended order can't be cancelled yet");
            tokio::time::sleep(patience.next_wait()).await;
        }
    }

    // ends by itself only for an order answered no, or gone: one answered yes is looked for until it is dropped
    async fn see_through(&self, order: OrderId) -> OrderId {
        let mut patience = Patience::new();

        let (open, courier) = loop {
            match self.take(order).await {
                Ok(Some((open, courier))) => break (self.orders.open(open), courier),
                Ok(None) => return order,
                Err(error) => {
                    warn!(%error, %order, "the order can't be answered yet");
                    tokio::time::sleep(patience.next_wait()).await;
                }
            }
        };

        patience = Patience::new();

        let mut seen = S::default();
        let mut has_looked = false;

        loop {
            let looked = async {
                let again = self.look.look(&open, &mut seen, &courier).await?;
                let is_through = match again {
                    Again::Underway(_) => false,
                    Again::After(_) | Again::OnNews(_) | Again::Never => true,
                };

                if is_through && !has_looked {
                    self.broker.looked(order, None).await?;
                    has_looked = true;

                    let after = OffsetDateTime::now_utc() - open.order().published_at();
                    info!(%order, seconds_since_published = after.whole_seconds(), "looked through");
                }

                Ok::<_, LookError>(again)
            }
            .await;

            let again = match looked {
                Ok(again) => {
                    patience = Patience::new();
                    again
                }
                Err(error) => {
                    let wait = patience.next_wait();
                    warn!(%error, %order, again_in = wait.as_secs(), "the look missed something");

                    if !has_looked && patience.has_run_out() {
                        let missed = error.to_string();

                        if let Err(error) = self.broker.looked(order, Some(&missed)).await {
                            warn!(%error, %order, "the broker isn't told that the look keeps missing something");
                        }
                    }

                    Again::After(wait)
                }
            };

            match again {
                Again::After(wait) | Again::Underway(wait) => tokio::time::sleep(wait).await,
                Again::OnNews(mut news) => {
                    if news.changed().await.is_err() {
                        std::future::pending::<()>().await;
                    }
                }
                Again::Never => std::future::pending().await,
            }
        }
    }

    async fn take(
        &self,
        order: OrderId,
    ) -> Result<Option<(OpenOrder<Q>, Courier<'a>)>, AnswerOrderError> {
        let Some(offered) = self.broker.order(order).await? else {
            return Ok(None);
        };

        match AnswerOrder::new(self.broker, self.judge, self.answers).run(&offered).await? {
            Answer::Yes { query, reason } => {
                info!(%order, reason, "answered yes");

                let courier = Courier::assigned(self.broker, order).await?;

                Ok(Some((OpenOrder::new(offered, query), courier)))
            }
            Answer::No { reason } => {
                info!(%order, reason, "answered no");

                Ok(None)
            }
        }
    }
}

// how long to wait before the next try: longer with each that failed in a row. A person may be waiting for the first,
// and a site that keeps refusing is best left alone
struct Patience {
    failed: usize,
}

impl Patience {
    fn new() -> Self {
        Self { failed: 0 }
    }

    fn next_wait(&mut self) -> Duration {
        let waits = [5, 15, 60, 300, 600];
        let seconds = waits[self.failed.min(waits.len() - 1)];
        self.failed += 1;

        Duration::from_secs(seconds)
    }

    // what failed once is often over by the next try. What failed twice may go on so, and whoever waits should know
    fn has_run_out(&self) -> bool {
        self.failed > 1
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use async_trait::async_trait;
    use tokio::sync::{Mutex, watch};
    use tokio::time::Instant;
    use uuid::Uuid;

    use super::*;
    use crate::taking::broker::{Registered, Seq, Serving};
    use crate::taking::testing::{FakeAnswers, FakeBroker, FakeJudge, order};

    // what each look for each thing comes to, in turn; one with nothing left to come to never ends
    struct Scripted {
        started: Instant,
        script: Mutex<BTreeMap<String, VecDeque<Result<Again, LookError>>>>,
        looks: Mutex<Vec<(String, u64)>>,
    }

    impl Scripted {
        fn new<const N: usize>(script: [(&str, Vec<Result<Again, LookError>>); N]) -> Self {
            let script =
                script.into_iter().map(|(want, looks)| (want.to_owned(), looks.into())).collect();

            Self {
                started: Instant::now(),
                script: Mutex::new(script),
                looks: Mutex::new(Vec::new()),
            }
        }
    }

    #[async_trait]
    impl Look<String, ()> for Scripted {
        async fn look(
            &self,
            order: &OpenOrder<String>,
            _seen: &mut (),
            _courier: &Courier<'_>,
        ) -> Result<Again, LookError> {
            let at = self.started.elapsed().as_secs();
            self.looks.lock().await.push((order.query().clone(), at));

            let comes_to =
                self.script.lock().await.get_mut(order.query()).and_then(VecDeque::pop_front);

            match comes_to {
                Some(comes_to) => comes_to,
                None => std::future::pending().await,
            }
        }
    }

    async fn broker_with<const N: usize>(wants: [(u128, &str); N]) -> FakeBroker {
        let broker = FakeBroker::new();

        for (id, want) in wants {
            let order = order(id, want);
            broker.orders.lock().await.insert(order.id(), order);
        }

        broker
    }

    #[tokio::test(start_paused = true)]
    async fn an_order_waits_for_no_other_and_one_that_ends_is_dropped_wherever_it_stands() {
        let sofa = OrderId::new(Uuid::from_u128(1));
        let lamp = OrderId::new(Uuid::from_u128(2));
        let broker = broker_with([(1, "a sofa"), (2, "a lamp")]).await;
        let judge = FakeJudge::new();
        let answers = FakeAnswers::new();
        let orders = OpenOrders::new();

        // the sofa's look is underway until it ends, so it is never looked through; the lamp is looked for again and again
        let hourly = || Ok(Again::After(Duration::from_secs(3600)));
        let underway = Ok(Again::Underway(Duration::from_secs(60)));
        let look = Scripted::new([
            ("a sofa", vec![underway]),
            ("a lamp", vec![hourly(), hourly()]),
        ]);
        let desk = Desk::new(&broker, &judge, &answers, &look, &orders);

        let (followed, inbox) = mpsc::channel(8);
        let events = async {
            for event in [Event::Published(sofa), Event::Published(lamp)] {
                followed.send(Followed::Event(event)).await.unwrap();
            }
            tokio::time::sleep(Duration::from_secs(4000)).await;
            let open_at_first = orders.all().len();

            followed.send(Followed::Event(Event::Ended(sofa))).await.unwrap();
            tokio::time::sleep(Duration::from_secs(1)).await;
            let open_then = orders.all().iter().map(|open| open.id()).collect::<Vec<_>>();

            drop(followed);
            (open_at_first, open_then)
        };
        let ((), (open_at_first, open_then)) = tokio::join!(desk.keep(inbox), events);

        assert_eq!(
            *look.looks.lock().await,
            [
                ("a sofa".to_owned(), 0),
                ("a lamp".to_owned(), 0),
                ("a sofa".to_owned(), 60),
                ("a lamp".to_owned(), 3600),
            ]
        );
        assert_eq!(*broker.looked.lock().await, [(lamp, None)]);
        assert_eq!(open_at_first, 2);
        assert_eq!(open_then, [lamp]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_look_that_missed_something_is_taken_again_and_told_of_once_it_has_twice() {
        let sofa = OrderId::new(Uuid::from_u128(1));
        let broker = broker_with([(1, "a sofa")]).await;
        let judge = FakeJudge::new();
        let answers = FakeAnswers::new();
        let orders = OpenOrders::new();

        let missed = || Err(LookError::new("a challenge"));
        let (news, listened) = watch::channel(());
        let look = Scripted::new([(
            "a sofa",
            vec![
                missed(),
                missed(),
                Ok(Again::OnNews(listened)),
                missed(),
                Ok(Again::Never),
            ],
        )]);
        let desk = Desk::new(&broker, &judge, &answers, &look, &orders);

        let (followed, inbox) = mpsc::channel(8);
        let events = async {
            followed.send(Followed::Event(Event::Published(sofa))).await.unwrap();
            tokio::time::sleep(Duration::from_secs(100)).await;
            let told_at_first = broker.looked.lock().await.clone();

            news.send_replace(());
            tokio::time::sleep(Duration::from_secs(1000)).await;

            drop(followed);
            told_at_first
        };
        let ((), told_at_first) = tokio::join!(desk.keep(inbox), events);

        let looks = look.looks.lock().await.iter().map(|(_, at)| *at).collect::<Vec<_>>();
        assert_eq!(looks, [0, 5, 20, 100, 105]);
        assert_eq!(
            told_at_first,
            [(sofa, Some("a challenge".to_owned())), (sofa, None)]
        );
        assert_eq!(*broker.looked.lock().await, told_at_first);
    }

    #[tokio::test(start_paused = true)]
    async fn an_order_that_cant_be_answered_is_tried_again_and_one_no_longer_offered_is_dropped() {
        let sofa = OrderId::new(Uuid::from_u128(1));
        let lamp = OrderId::new(Uuid::from_u128(2));
        let broker = broker_with([(1, "a sofa"), (2, "a lamp")]).await;
        let judge = FakeJudge::new();
        let answers = FakeAnswers::new();
        let orders = OpenOrders::new();
        let look = Scripted::new([("a sofa", vec![Ok(Again::Never)]), ("a lamp", Vec::new())]);
        let desk = Desk::new(&broker, &judge, &answers, &look, &orders);

        *judge.failing.lock().await = true;

        let (followed, inbox) = mpsc::channel(8);
        let registered = |offers| Followed::Registered(Registered::new(Seq::new(7), offers));
        let events = async {
            followed.send(registered(vec![sofa])).await.unwrap();
            tokio::time::sleep(Duration::from_secs(1)).await;
            let waiting = orders.waiting();

            *judge.failing.lock().await = false;
            tokio::time::sleep(Duration::from_secs(10)).await;
            let answered = orders.all().len();

            followed.send(registered(vec![lamp])).await.unwrap();
            tokio::time::sleep(Duration::from_secs(1)).await;
            let open = orders.all().iter().map(|open| open.id()).collect::<Vec<_>>();

            drop(followed);
            (waiting, answered, open)
        };
        let ((), (waiting, answered, open)) = tokio::join!(desk.keep(inbox), events);

        assert_eq!((waiting, answered), (1, 1));
        assert_eq!(open, [lamp]);
    }

    #[tokio::test(start_paused = true)]
    async fn what_was_placed_for_an_order_ends_with_it_and_for_one_ended_while_away_at_registration()
     {
        let sofa = OrderId::new(Uuid::from_u128(1));
        let lamp = OrderId::new(Uuid::from_u128(2));
        let gone = OrderId::new(Uuid::from_u128(3));
        let for_the_sofa = OrderId::new(Uuid::from_u128(10));
        let for_the_lamp = OrderId::new(Uuid::from_u128(11));
        let for_the_gone = OrderId::new(Uuid::from_u128(12));
        let broker = broker_with([(1, "a sofa"), (2, "a lamp")]).await;
        let judge = FakeJudge::new();
        let answers = FakeAnswers::new();
        let orders = OpenOrders::new();
        let look = Scripted::new([("a sofa", Vec::new()), ("a lamp", Vec::new())]);
        let desk = Desk::new(&broker, &judge, &answers, &look, &orders);

        broker.serving.lock().await.extend([
            Serving::new(for_the_sofa, sofa),
            Serving::new(for_the_lamp, lamp),
            Serving::new(for_the_gone, gone),
        ]);

        let (followed, inbox) = mpsc::channel(8);
        let events = async {
            let registered = Registered::new(Seq::new(7), vec![sofa, lamp]);
            followed.send(Followed::Registered(registered)).await.unwrap();
            tokio::time::sleep(Duration::from_secs(1)).await;
            let cancelled_at_start = broker.cancelled.lock().await.clone();

            followed.send(Followed::Event(Event::Ended(sofa))).await.unwrap();
            tokio::time::sleep(Duration::from_secs(1)).await;

            drop(followed);
            cancelled_at_start
        };
        let ((), cancelled_at_start) = tokio::join!(desk.keep(inbox), events);

        assert_eq!(cancelled_at_start, [for_the_gone]);
        assert_eq!(*broker.cancelled.lock().await, [for_the_gone, for_the_sofa]);
        assert_eq!(
            *broker.serving.lock().await,
            [Serving::new(for_the_lamp, lamp)]
        );
    }
}
