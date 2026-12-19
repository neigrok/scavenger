use std::cmp::Reverse;
use std::collections::BTreeMap;

use time::OffsetDateTime;
use time::macros::format_description;

// a post's or a comment's id as Reddit writes it, in base 36: "1h2x3yz"
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RedditId(String);

impl RedditId {
    pub fn new(id: &str) -> Option<Self> {
        let base36 = id
            .chars()
            .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit());
        if id.is_empty() || id.len() > 13 || !base36 {
            return None;
        }

        Some(Self(id.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

// what one person said in a thread, in one line: the post that opened it, at depth 0, or a reply, one deeper than what
// it answers
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    author: String,
    text: String,
    score: i64,
    posted: OffsetDateTime,
    url: String,
    depth: usize,
}

impl Message {
    pub fn new(author: &str, text: &str, score: i64, posted: OffsetDateTime, url: &str) -> Self {
        Self {
            author: author.to_owned(),
            text: text.split_whitespace().collect::<Vec<_>>().join(" "),
            score,
            posted,
            url: url.to_owned(),
            depth: 0,
        }
    }

    pub fn with_depth(self, depth: usize) -> Self {
        Self { depth, ..self }
    }

    pub fn author(&self) -> &str {
        &self.author
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn score(&self) -> i64 {
        self.score
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn depth(&self) -> usize {
        self.depth
    }

    // when it was said, as a reader weighs it: "Aug 2024"
    pub fn month(&self) -> String {
        let format = format_description!("[month repr:short] [year]");

        match self.posted.format(&format) {
            Ok(month) => month,
            Err(error) => unreachable!("a time has a month and a year: {error}"),
        }
    }

    // a reply deleted or removed says nothing, and Reddit's own moderator bot says nothing about the thing
    pub fn says_nothing(&self) -> bool {
        let gone = ["", "[deleted]", "[removed]"].contains(&self.text.as_str());

        gone || self.author == "AutoModerator"
    }
}

// a thread as a search finds it: the post that opened it, and its replies counted as the archive last saw them
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Post {
    id: RedditId,
    subreddit: String,
    title: String,
    adult: bool,
    replies: u32,
    message: Message,
}

impl Post {
    pub fn new(
        id: RedditId,
        subreddit: &str,
        title: &str,
        adult: bool,
        replies: u32,
        message: Message,
    ) -> Self {
        Self {
            id,
            subreddit: subreddit.to_owned(),
            title: title.to_owned(),
            adult,
            replies,
            message,
        }
    }

    pub fn with_replies(self, replies: u32) -> Self {
        Self { replies, ..self }
    }

    pub fn id(&self) -> &RedditId {
        &self.id
    }

    pub fn subreddit(&self) -> &str {
        &self.subreddit
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn adult(&self) -> bool {
        self.adult
    }

    pub fn replies(&self) -> u32 {
        self.replies
    }

    pub fn message(&self) -> &Message {
        &self.message
    }
}

// a reply as an archive keeps it, in no order: its id, and the id of what it answers, the post's or a comment's
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    id: RedditId,
    answers: RedditId,
    message: Message,
}

impl Reply {
    pub fn new(id: RedditId, answers: RedditId, message: Message) -> Self {
        Self {
            id,
            answers,
            message,
        }
    }
}

// a thread as it is read: the post, then its replies as people ranked them, each followed by its own, up to about
// twenty minutes of reading. A reply to one the archive doesn't have is left out, as nothing would tell what it answers
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thread {
    post: Post,
    messages: Vec<Message>,
}

impl Thread {
    const MOST_WORDS: usize = 3000;

    pub fn new(post: Post, replies: &[Reply]) -> Self {
        let mut answered: BTreeMap<&RedditId, Vec<&Reply>> = BTreeMap::new();
        for reply in replies {
            answered.entry(&reply.answers).or_default().push(reply);
        }
        for answers in answered.values_mut() {
            answers.sort_by_key(|reply| Reverse(reply.message.score));
        }

        let mut words = post.message.text.split_whitespace().count();
        let mut messages = vec![post.message.clone()];

        // the best of the replies on top, so it is read first. One that says nothing is left out, and its own take its
        // place, so none looks like an answer to the reply above it
        let mut unread = answered
            .get(&post.id)
            .into_iter()
            .flatten()
            .rev()
            .map(|reply| (*reply, 1))
            .collect::<Vec<_>>();
        while let Some((reply, depth)) = unread.pop() {
            if words >= Self::MOST_WORDS {
                break;
            }

            let own_depth = match reply.message.says_nothing() {
                true => depth,
                false => {
                    words += reply.message.text.split_whitespace().count();
                    messages.push(reply.message.clone().with_depth(depth));
                    depth + 1
                }
            };

            let own = answered.get(&reply.id).into_iter().flatten().rev();
            unread.extend(own.map(|own| (*own, own_depth)));
        }

        Self { post, messages }
    }

    pub fn post(&self) -> &Post {
        &self.post
    }

    pub fn messages(&self) -> &[Message] {
        &self.messages
    }

    pub fn replies(&self) -> usize {
        self.messages.len() - 1
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    #[test]
    fn a_thread_reads_its_best_replies_first_each_followed_by_its_own_and_stops_after_twenty_minutes_of_reading()
     {
        let id = |id: &str| RedditId::new(id).unwrap();
        let said = |author: &str, text: &str, score: i64| {
            Message::new(
                author,
                text,
                score,
                datetime!(2024-08-27 10:00 UTC),
                "https://www.reddit.com/r/a/",
            )
        };
        let post = Post::new(
            id("post"),
            "strollers",
            "Big stroller?",
            false,
            9,
            said("john_doe", "Is the  big stroller\n\nworth it?", 20),
        );
        let replies = [
            Reply::new(
                id("c1"),
                id("post"),
                said("jane_doe", "The wheel squeaks.", 10),
            ),
            Reply::new(id("c2"), id("c1"), said("john_doe", "Ours too.", 5)),
            Reply::new(
                id("c3"),
                id("post"),
                said("jack_doe", "Never had a problem.", 40),
            ),
            Reply::new(
                id("c4"),
                id("post"),
                said("AutoModerator", "Please read the rules.", 1),
            ),
            Reply::new(id("c5"), id("post"), said("[deleted]", "[deleted]", 30)),
            Reply::new(
                id("c6"),
                id("c5"),
                said("jill_doe", "The fold is stiff.", 2),
            ),
            Reply::new(id("c7"), id("gone"), said("jim_doe", "Agreed.", 50)),
            Reply::new(
                id("c8"),
                id("post"),
                said("joe_doe", &"word ".repeat(3000), 3),
            ),
            Reply::new(
                id("c9"),
                id("post"),
                said("jay_doe", "Too late to be read.", 2),
            ),
        ];

        let thread = Thread::new(post, &replies);
        let read = thread.messages().iter().map(|message| (message.depth(), message.author()));

        assert_eq!(
            read.collect::<Vec<_>>(),
            [
                (0, "john_doe"),
                (1, "jack_doe"),
                (1, "jill_doe"),
                (1, "jane_doe"),
                (2, "john_doe"),
                (1, "joe_doe"),
            ]
        );
        assert_eq!(thread.messages()[0].text(), "Is the big stroller worth it?");
        assert_eq!(thread.messages()[0].month(), "Aug 2024");
        assert_eq!(thread.replies(), 5);
    }

    #[test]
    fn an_id_is_reddits_base_36() {
        let ids = ["1h2x3yz", "", "1H2X", "1h2/x", "abcdefghijklmn"]
            .map(|id| RedditId::new(id).is_some());

        assert_eq!(ids, [true, false, false, false, false]);
    }
}
