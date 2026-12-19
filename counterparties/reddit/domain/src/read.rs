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

// the threads read for an inquiry, numbered from 1 in the order the model reads them, which a claim has to stand on
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadsRead {
    threads: Vec<Thread>,
}

impl ThreadsRead {
    pub fn new(threads: Vec<Thread>) -> Self {
        Self { threads }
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
    use crate::thread::{Found, Message, ThreadId};

    #[test]
    fn a_claim_stands_on_a_message_read_and_opens_on_it() {
        let found = Found::new(
            ThreadId::new("1abc").unwrap(),
            "strollers",
            "Big stroller?",
            4,
            false,
        );
        let said = |author: &str, url: &str, depth: usize| {
            Message::new(
                author,
                "The wheel squeaks.",
                10,
                datetime!(2024-08-27 10:00 UTC),
                url,
                depth,
            )
        };
        let opening = said(
            "john_doe",
            "https://www.reddit.com/r/strollers/comments/1abc/big/",
            0,
        );
        let reply = said(
            "jane_doe",
            "https://www.reddit.com/r/strollers/comments/1abc/big/c1/",
            1,
        );
        let read = ThreadsRead::new(vec![Thread::new(found, opening, &[reply])]);
        let quoted = |thread: usize, message: usize| {
            let claim = read.claim(&Quoted::new(
                thread,
                message,
                "The wheel squeaks.",
                "an owner",
            ));
            claim.map(|claim| (claim.url().to_owned(), claim.when().map(str::to_owned)))
        };

        let claims = [
            quoted(1, 2),
            quoted(1, 1),
            quoted(1, 3),
            quoted(2, 1),
            quoted(0, 1),
            quoted(1, 0),
        ];

        assert_eq!(
            claims,
            [
                Some((
                    "https://www.reddit.com/r/strollers/comments/1abc/big/c1/".to_owned(),
                    Some("Aug 2024".to_owned())
                )),
                Some((
                    "https://www.reddit.com/r/strollers/comments/1abc/big/".to_owned(),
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
