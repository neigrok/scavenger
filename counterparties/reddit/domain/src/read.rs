use counterparty_domain::report::{Claim, Grounds};

use crate::thread::Thread;

// a claim as the model proposes it: the thread by its number among those read, and the message in it by its number,
// the post that opened it being the first, both from 1
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quoted {
    thread: usize,
    message: usize,
    says: String,
    who: String,
}

impl Quoted {
    pub fn new(thread: usize, message: usize, says: &str, who: &str) -> Self {
        Self {
            thread,
            message,
            says: says.to_owned(),
            who: who.to_owned(),
        }
    }
}

// the threads read for an inquiry that have something to tell, numbered from 1 in the order the model reads them,
// which a claim has to stand on
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadsRead {
    threads: Vec<Thread>,
}

impl ThreadsRead {
    // a report rests on this many at most, the first of the shortlist
    const MOST: usize = 6;
    // a thread with fewer is only a question
    const FEWEST_REPLIES: usize = 3;

    pub fn new(threads: Vec<Thread>) -> Self {
        let threads = threads
            .into_iter()
            .filter(|thread| thread.replies() >= Self::FEWEST_REPLIES)
            .take(Self::MOST);

        Self {
            threads: threads.collect(),
        }
    }

    pub fn threads(&self) -> &[Thread] {
        &self.threads
    }

    pub fn is_empty(&self) -> bool {
        self.threads.is_empty()
    }
}

impl Grounds for ThreadsRead {
    type Proposed = Quoted;

    // a claim stands on a message read, and opens on it; when it was said is when the message was posted, which the
    // model isn't asked
    fn claim(&self, quoted: &Quoted) -> Option<Claim> {
        let thread = self.threads.get(quoted.thread.checked_sub(1)?)?;
        let message = thread.messages().get(quoted.message.checked_sub(1)?)?;

        Some(Claim::new(
            &quoted.says,
            &quoted.who,
            Some(&message.month()),
            message.url(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;
    use crate::thread::{Message, Post, RedditId, Reply};

    #[test]
    fn threads_with_three_replies_or_more_are_read_six_at_most_and_a_claim_stands_on_a_message_in_them()
     {
        let id = |id: &str| RedditId::new(id).unwrap();
        let thread = |post: &str, replies: usize| {
            let url = format!("https://www.reddit.com/r/strollers/comments/{post}/big/");
            let said = |url: &str| {
                Message::new(
                    "john_doe",
                    "The wheel squeaks.",
                    10,
                    datetime!(2024-08-27 10:00 UTC),
                    url,
                )
            };
            let replies = (1..=replies).map(|number| {
                Reply::new(
                    id(&format!("c{number}")),
                    id(post),
                    said(&format!("{url}c{number}/")),
                )
            });
            Thread::new(
                Post::new(id(post), "strollers", "Big stroller?", false, 3, said(&url)),
                &replies.collect::<Vec<_>>(),
            )
        };
        let quiet = thread("quiet", 2);
        let busy = [
            "first", "second", "third", "fourth", "fifth", "sixth", "seventh",
        ]
        .map(|post| thread(post, 3));

        let read = ThreadsRead::new([vec![quiet], busy.to_vec()].concat());
        let quoted = |thread: usize, message: usize| {
            let claim = read.claim(&Quoted::new(
                thread,
                message,
                "The wheel squeaks.",
                "an owner",
            ));
            claim.map(|claim| (claim.url().to_owned(), claim.when().map(str::to_owned)))
        };

        assert_eq!(
            read.threads().iter().map(|thread| thread.post().id().as_str()).collect::<Vec<_>>(),
            ["first", "second", "third", "fourth", "fifth", "sixth"]
        );
        assert_eq!(
            [
                quoted(1, 2),
                quoted(1, 1),
                quoted(1, 5),
                quoted(7, 1),
                quoted(0, 1),
                quoted(1, 0)
            ],
            [
                Some((
                    "https://www.reddit.com/r/strollers/comments/first/big/c1/".to_owned(),
                    Some("Aug 2024".to_owned())
                )),
                Some((
                    "https://www.reddit.com/r/strollers/comments/first/big/".to_owned(),
                    Some("Aug 2024".to_owned())
                )),
                None,
                None,
                None,
                None,
            ]
        );
    }
}
