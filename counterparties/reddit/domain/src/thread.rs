use time::OffsetDateTime;
use time::macros::format_description;

// a thread's id as Reddit writes it, in base 36: "1h2x3yz"
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ThreadId(String);

impl ThreadId {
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

// a thread as a search shows it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    id: ThreadId,
    subreddit: String,
    title: String,
    replies: u32,
    adult: bool,
}

impl Found {
    pub fn new(id: ThreadId, subreddit: &str, title: &str, replies: u32, adult: bool) -> Self {
        Self {
            id,
            subreddit: subreddit.to_owned(),
            title: title.to_owned(),
            replies,
            adult,
        }
    }

    pub fn id(&self) -> &ThreadId {
        &self.id
    }

    pub fn subreddit(&self) -> &str {
        &self.subreddit
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn replies(&self) -> u32 {
        self.replies
    }

    pub fn adult(&self) -> bool {
        self.adult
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
    pub fn new(
        author: &str,
        text: &str,
        score: i64,
        posted: OffsetDateTime,
        url: &str,
        depth: usize,
    ) -> Self {
        Self {
            author: author.to_owned(),
            text: text.split_whitespace().collect::<Vec<_>>().join(" "),
            score,
            posted,
            url: url.to_owned(),
            depth,
        }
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

// a thread as it is read: the post that opened it, then its replies as Reddit ranks them, each after what it answers,
// up to about twenty minutes of reading
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thread {
    found: Found,
    messages: Vec<Message>,
}

impl Thread {
    const MOST_WORDS: usize = 3000;

    pub fn new(found: Found, opening: Message, replies: &[Message]) -> Self {
        let mut words = opening.text().split_whitespace().count();
        let mut messages = vec![opening];

        for reply in replies.iter().filter(|reply| !reply.says_nothing()) {
            if words >= Self::MOST_WORDS {
                break;
            }

            words += reply.text().split_whitespace().count();
            messages.push(reply.clone());
        }

        Self { found, messages }
    }

    pub fn found(&self) -> &Found {
        &self.found
    }

    pub fn messages(&self) -> &[Message] {
        &self.messages
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    #[test]
    fn a_thread_reads_its_post_then_replies_that_say_something_until_twenty_minutes_of_reading() {
        let found = Found::new(
            ThreadId::new("1abc").unwrap(),
            "strollers",
            "Big stroller?",
            4,
            false,
        );
        let said = |author: &str, text: &str| {
            Message::new(
                author,
                text,
                10,
                datetime!(2024-08-27 10:00 UTC),
                "https://www.reddit.com/r/a/",
                1,
            )
        };
        let opening = said("john_doe", "Is the  big stroller\n\nworth it?");
        let replies = [
            said("jane_doe", "The wheel squeaks."),
            said("AutoModerator", "Please read the rules."),
            said("[deleted]", "[deleted]"),
            said("jack_doe", "[removed]"),
            said("jim_doe", &"word ".repeat(3000)),
            said("joe_doe", "Never heard."),
        ];

        let thread = Thread::new(found, opening, &replies);
        let read = thread.messages().iter().map(|message| (message.author(), message.text().len()));

        assert_eq!(
            read.collect::<Vec<_>>(),
            [("john_doe", 29), ("jane_doe", 18), ("jim_doe", 14999)]
        );
        assert_eq!(thread.messages()[0].text(), "Is the big stroller worth it?");
        assert_eq!(thread.messages()[0].month(), "Aug 2024");
    }

    #[test]
    fn a_thread_id_is_reddits_base_36() {
        let ids = ["1h2x3yz", "", "1H2X", "1h2/x", "abcdefghijklmn"]
            .map(|id| ThreadId::new(id).is_some());

        assert_eq!(ids, [true, false, false, false, false]);
    }
}
