use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::Instant;
use tracing::{info, warn};

pub const LONGEST_PAUSE: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Ticket<P> {
    priority: P,
    seq: Reverse<u64>,
}

#[derive(Debug)]
struct State<P> {
    waiting: BTreeSet<Ticket<P>>,
    // how many turns are on, and when the last one was taken
    on: usize,
    last_taken_at: Option<Instant>,
    seq: u64,
    pause: Duration,
}

// keeps the pace a site is asked at, for everybody in the process together: no more than so many at once, the most
// pressing first, each an interval after the one before. A site that challenges is asked one at a time until it answers
pub struct Limiter<P> {
    at_once: usize,
    interval: Duration,
    changed: Notify,
    state: Mutex<State<P>>,
}

// a place in the queue, and then the turn itself: held until the site has answered. Dropped at any time, waiting or
// taken, it lets the next one go
#[must_use = "the turn is the next one's as soon as it is dropped"]
pub struct Turn<'a, P: Copy + Ord> {
    limiter: &'a Limiter<P>,
    ticket: Ticket<P>,
}

impl<P: Copy + Ord> Limiter<P> {
    pub fn new(at_once: usize, interval: Duration) -> Self {
        Self {
            at_once,
            interval,
            changed: Notify::new(),
            state: Mutex::new(State {
                waiting: BTreeSet::new(),
                on: 0,
                last_taken_at: None,
                seq: 0,
                pause: Duration::ZERO,
            }),
        }
    }

    pub async fn turn(&self, priority: P) -> Turn<'_, P> {
        let turn = Turn::queued(self, priority);

        loop {
            // listened to before the queue is read, so nothing that changes in between is missed
            let changed = self.changed.notified();

            let Some(at) = turn.take() else {
                changed.await;
                continue;
            };

            if at <= Instant::now() {
                return turn;
            }

            // somebody more pressing may come meanwhile
            tokio::select! {
                _ = tokio::time::sleep_until(at) => {}
                _ = changed => {}
            }
        }
    }

    pub fn challenged(&self) {
        let mut state = self.state();

        state.pause = if state.pause.is_zero() {
            self.interval
        } else {
            (state.pause * 2).min(LONGEST_PAUSE)
        };

        // backing off is how a challenge is met; a site that still challenges at the longest pause has shut it out
        let pause_seconds = state.pause.as_secs_f64();
        match state.pause < LONGEST_PAUSE {
            true => info!(
                pause_seconds,
                "the site challenges, so it is asked one at a time"
            ),
            false => warn!(
                pause_seconds,
                "the site keeps challenging, so it is asked only at the longest pause"
            ),
        }
    }

    pub fn read(&self) {
        self.state().pause = Duration::ZERO;
    }

    pub fn pause(&self) -> Duration {
        self.state().pause
    }

    // the state is whole between any two statements, so one who panicked holding it left it fit to use
    fn state(&self) -> MutexGuard<'_, State<P>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<'a, P: Copy + Ord> Turn<'a, P> {
    fn queued(limiter: &'a Limiter<P>, priority: P) -> Self {
        let mut state = limiter.state();
        state.seq += 1;

        let ticket = Ticket {
            priority,
            seq: Reverse(state.seq),
        };
        state.waiting.insert(ticket);

        Self { limiter, ticket }
    }

    // when the turn may start, if it is this one's: taken at once when that is now
    fn take(&self) -> Option<Instant> {
        let mut state = self.limiter.state();
        let at_once = if state.pause.is_zero() {
            self.limiter.at_once
        } else {
            1
        };

        if state.on >= at_once || state.waiting.last() != Some(&self.ticket) {
            return None;
        }

        let now = Instant::now();
        let next_at = state.last_taken_at.map_or(now, |taken_at| {
            taken_at + self.limiter.interval + state.pause
        });

        if next_at <= now {
            state.waiting.remove(&self.ticket);
            state.on += 1;
            state.last_taken_at = Some(now);

            // there may be a turn beside this one
            drop(state);
            self.limiter.changed.notify_waiters();
        }

        Some(next_at)
    }
}

impl<P: Copy + Ord> Drop for Turn<'_, P> {
    fn drop(&mut self) {
        let mut state = self.limiter.state();
        let was_waiting = state.waiting.remove(&self.ticket);

        if !was_waiting {
            state.on -= 1;
        }

        drop(state);
        self.limiter.changed.notify_waiters();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    enum Need {
        Walk,
        Latest,
        Delivery,
    }

    #[tokio::test(start_paused = true)]
    async fn turns_go_one_at_a_time_by_priority_and_an_interval_apart() {
        let limiter = Limiter::new(1, Duration::from_secs(1));
        let started = Instant::now();
        let served = Mutex::new(Vec::new());

        let ask = async |need: Need, comes_after: u64, takes: u64| {
            tokio::time::sleep(Duration::from_millis(comes_after)).await;
            let turn = limiter.turn(need).await;

            served.lock().unwrap().push((need, started.elapsed().as_millis()));
            tokio::time::sleep(Duration::from_millis(takes)).await;
            drop(turn);
        };

        // the second turn takes longer than the interval, and nobody asks before it is over
        tokio::join!(
            ask(Need::Walk, 0, 100),
            ask(Need::Walk, 10, 0),
            ask(Need::Latest, 20, 0),
            ask(Need::Delivery, 30, 3000),
        );

        assert_eq!(
            *served.lock().unwrap(),
            [
                (Need::Walk, 0),
                (Need::Delivery, 1000),
                (Need::Latest, 4000),
                (Need::Walk, 5000),
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn several_turns_are_on_at_once_whoever_takes_them_but_one_while_the_site_challenges() {
        let limiter = Limiter::new(2, Duration::from_secs(1));
        let started = Instant::now();
        let served = Mutex::new(Vec::new());

        let ask = async |name: &'static str, takes: u64| {
            let turn = limiter.turn(Need::Delivery).await;
            served.lock().unwrap().push((name, started.elapsed().as_secs()));

            tokio::time::sleep(Duration::from_secs(takes)).await;
            limiter.read();
            drop(turn);
        };

        // the sofa and the lamp are read side by side, and the chair waits for the first of them to be done
        tokio::join!(ask("a sofa", 4), ask("a lamp", 5), ask("a chair", 2));

        // at 6 s the site challenges: after the interval and the pause it is asked alone, until it answers
        let challenged = limiter.turn(Need::Delivery).await;
        limiter.challenged();
        drop(challenged);
        tokio::join!(
            ask("another sofa", 7),
            ask("another lamp", 7),
            ask("another chair", 1)
        );

        assert_eq!(
            *served.lock().unwrap(),
            [
                ("a sofa", 0),
                ("a lamp", 1),
                ("a chair", 4),
                ("another sofa", 8),
                ("another lamp", 15),
                ("another chair", 16),
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_turn_given_up_waiting_or_taken_lets_the_next_go() {
        let limiter = Limiter::new(1, Duration::from_secs(1));
        let first = limiter.turn(Need::Delivery).await;

        let given_up_waiting =
            tokio::time::timeout(Duration::from_millis(100), limiter.turn(Need::Delivery)).await;
        assert!(given_up_waiting.is_err());

        drop(first);

        let next = tokio::time::timeout(Duration::from_secs(2), limiter.turn(Need::Walk)).await;
        assert!(next.is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn challenges_double_the_pause_up_to_a_minute_and_a_page_read_clears_it() {
        let limiter = Limiter::new(1, Duration::from_secs(1));
        let started = Instant::now();

        let challenged = limiter.turn(Need::Walk).await;
        limiter.challenged();
        limiter.challenged();
        assert_eq!(limiter.pause(), Duration::from_secs(2));
        drop(challenged);

        // the interval, and the pause on top
        let next = limiter.turn(Need::Walk).await;
        assert_eq!(started.elapsed(), Duration::from_secs(3));
        drop(next);

        for _ in 0..20 {
            limiter.challenged();
        }
        assert_eq!(limiter.pause(), LONGEST_PAUSE);

        limiter.read();
        assert_eq!(limiter.pause(), Duration::ZERO);
    }
}
