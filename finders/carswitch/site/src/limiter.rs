use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::time::{Duration, Instant};

use tokio::sync::{Mutex, Notify};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    Walk,
    Latest,
    HotAd,
    Delivery,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Waiter {
    priority: Priority,
    seq: Reverse<u64>,
}

#[derive(Debug)]
struct State {
    next_at: Instant,
    queue: BinaryHeap<Waiter>,
    seq: u64,
    pause: Duration,
}

pub struct Limiter {
    interval: Duration,
    changed: Notify,
    state: Mutex<State>,
}

pub const LONGEST_PAUSE: Duration = Duration::from_secs(60);

impl Limiter {
    pub fn new(interval: Duration) -> Self {
        Self {
            interval,
            changed: Notify::new(),
            state: Mutex::new(State {
                next_at: Instant::now(),
                queue: BinaryHeap::new(),
                seq: 0,
                pause: Duration::ZERO,
            }),
        }
    }

    pub async fn acquire(&self, priority: Priority) {
        let ticket = {
            let mut state = self.state.lock().await;
            state.seq += 1;

            let waiter = Waiter {
                priority,
                seq: Reverse(state.seq),
            };

            state.queue.push(waiter);
            waiter
        };

        loop {
            let notified = self.changed.notified();

            if self.head().await != Some(ticket) {
                notified.await;
                continue;
            }

            let wait = self.wait().await;

            if !wait.is_zero() {
                tokio::time::sleep(wait).await;
            }

            let mut state = self.state.lock().await;

            if state.queue.peek() != Some(&ticket) {
                continue;
            }

            state.queue.pop();
            state.next_at = Instant::now() + self.interval + state.pause;

            drop(state);
            self.changed.notify_waiters();
            return;
        }
    }

    pub async fn challenged(&self) {
        let mut state = self.state.lock().await;

        state.pause = if state.pause.is_zero() {
            self.interval
        } else {
            (state.pause * 2).min(LONGEST_PAUSE)
        };
    }

    pub async fn read(&self) {
        let mut state = self.state.lock().await;

        state.pause = Duration::ZERO;
    }

    pub async fn pause(&self) -> Duration {
        self.state.lock().await.pause
    }

    async fn head(&self) -> Option<Waiter> {
        self.state.lock().await.queue.peek().copied()
    }

    async fn wait(&self) -> Duration {
        let state = self.state.lock().await;

        state.next_at.saturating_duration_since(Instant::now())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex as StdMutex};

    use super::*;

    fn interval() -> Duration {
        Duration::from_millis(1)
    }

    #[tokio::test]
    async fn calls_are_served_by_priority_whatever_order_they_arrived_in() {
        let limiter = Arc::new(Limiter::new(Duration::from_millis(100)));
        limiter.acquire(Priority::Walk).await;

        let served = Arc::new(StdMutex::new(Vec::new()));
        let mut tasks = Vec::new();

        for (priority, name, delay) in [
            (Priority::Walk, "walk", 0),
            (Priority::Latest, "latest", 5),
            (Priority::Delivery, "delivery", 10),
        ] {
            let limiter = Arc::clone(&limiter);
            let served = Arc::clone(&served);

            tasks.push(tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(delay)).await;
                limiter.acquire(priority).await;
                served.lock().unwrap().push(name);
            }));
        }

        for task in tasks {
            task.await.unwrap();
        }

        assert_eq!(*served.lock().unwrap(), ["delivery", "latest", "walk"]);
    }

    #[tokio::test]
    async fn challenges_double_the_pause_up_to_a_minute_and_a_page_read_clears_it() {
        let limiter = Limiter::new(interval());

        limiter.challenged().await;
        assert_eq!(limiter.pause().await, interval());

        limiter.challenged().await;
        assert_eq!(limiter.pause().await, interval() * 2);

        for _ in 0..20 {
            limiter.challenged().await;
        }
        assert_eq!(limiter.pause().await, LONGEST_PAUSE);

        limiter.read().await;
        assert_eq!(limiter.pause().await, Duration::ZERO);
    }
}
