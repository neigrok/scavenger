use std::time::Duration;

use reddit_domain::thread::{Found, Message, Thread, ThreadId};
use serde::Deserialize;
use serde_json::Value;
use time::OffsetDateTime;

// where a permalink is read
const SITE: &str = "https://www.reddit.com";

// an app's token, for as long as Reddit says it lasts
#[derive(Deserialize)]
pub struct TokenIn {
    access_token: String,
    expires_in: u64,
}

impl TokenIn {
    pub fn bearer(&self) -> &str {
        &self.access_token
    }

    pub fn lasts(&self) -> Duration {
        Duration::from_secs(self.expires_in)
    }
}

// a page of things as Reddit lists them, each by its kind: "t3" a post, "t1" a comment, "more" those left unlisted
#[derive(Deserialize)]
pub struct ListingIn<T> {
    data: ChildrenIn<T>,
}

#[derive(Deserialize)]
struct ChildrenIn<T> {
    children: Vec<ThingIn<T>>,
}

#[derive(Deserialize)]
struct ThingIn<T> {
    kind: String,
    data: T,
}

#[derive(Deserialize)]
pub struct PostIn {
    id: String,
    subreddit: String,
    title: String,
    selftext: String,
    is_self: bool,
    url: String,
    author: String,
    score: i64,
    num_comments: u32,
    created_utc: f64,
    permalink: String,
    over_18: bool,
}

// a "more" reads as a comment of nothing, and is passed over by its kind
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct CommentIn {
    author: String,
    body: String,
    score: i64,
    created_utc: f64,
    permalink: String,
    depth: usize,
    // "" when it has none, else a listing of them
    replies: Value,
}

impl ListingIn<PostIn> {
    pub fn found(&self) -> Vec<Found> {
        let posts = self.data.children.iter().filter(|thing| thing.kind == "t3");
        let found = posts.filter_map(|thing| {
            let post = &thing.data;
            let id = ThreadId::new(&post.id)?;

            Some(Found::new(
                id,
                &post.subreddit,
                &post.title,
                post.num_comments,
                post.over_18,
            ))
        });

        found.collect()
    }
}

impl ListingIn<CommentIn> {
    // the comments in the order Reddit ranks them, each followed by its replies; one whose time can't be read is passed
    // over
    pub fn messages(&self) -> Vec<Message> {
        let mut messages = Vec::new();

        for thing in self.data.children.iter().filter(|thing| thing.kind == "t1") {
            let comment = &thing.data;
            let Ok(posted) = OffsetDateTime::from_unix_timestamp(comment.created_utc as i64) else {
                continue;
            };

            messages.push(Message::new(
                &comment.author,
                &comment.body,
                comment.score,
                posted,
                &format!("{SITE}{}", comment.permalink),
                comment.depth + 1,
            ));

            // a reply listing that doesn't read is left out with what it holds, as Reddit's "" for none is
            if let Ok(replies) =
                serde_json::from_value::<ListingIn<CommentIn>>(comment.replies.clone())
            {
                messages.extend(replies.messages());
            }
        }

        messages
    }
}

// a thread as Reddit gives it: a listing of its one post, then one of its comments
#[derive(Deserialize)]
pub struct ThreadIn(ListingIn<PostIn>, ListingIn<CommentIn>);

impl ThreadIn {
    // the post opens the thread with its text, or with its link when it is one
    pub fn thread(&self, found: &Found) -> Option<Thread> {
        let post = &self.0.data.children.iter().find(|thing| thing.kind == "t3")?.data;
        let posted = OffsetDateTime::from_unix_timestamp(post.created_utc as i64).ok()?;
        let text = match post.is_self {
            true => &post.selftext,
            false => &post.url,
        };
        let opening = Message::new(
            &post.author,
            text,
            post.score,
            posted,
            &format!("{SITE}{}", post.permalink),
            0,
        );

        Some(Thread::new(found.clone(), opening, &self.1.messages()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_reads_as_the_threads_it_shows() {
        let searched = r#"{"kind":"Listing","data":{"after":null,"children":[
            {"kind":"t3","data":{"id":"1abc","subreddit":"strollers","title":"Big stroller after a year?",
             "selftext":"How is it?","is_self":true,"url":"https://www.reddit.com/r/strollers/comments/1abc/big/",
             "author":"john_doe","score":120,"num_comments":45,"created_utc":1724752800.0,
             "permalink":"/r/strollers/comments/1abc/big/","over_18":false,"ups":120}},
            {"kind":"t3","data":{"id":"NOT-AN-ID","subreddit":"strollers","title":"Odd","selftext":"","is_self":false,
             "url":"https://example.com","author":"jane_doe","score":1,"num_comments":0,"created_utc":1724752800,
             "permalink":"/r/strollers/comments/x/odd/","over_18":false}}
        ]}}"#;

        let listing = serde_json::from_str::<ListingIn<PostIn>>(searched).unwrap();

        assert_eq!(
            listing.found(),
            [Found::new(
                ThreadId::new("1abc").unwrap(),
                "strollers",
                "Big stroller after a year?",
                45,
                false
            )]
        );
    }

    #[test]
    fn a_thread_reads_as_its_post_then_each_comment_before_its_replies_passing_over_those_unlisted()
    {
        let thread = r#"[
            {"kind":"Listing","data":{"children":[{"kind":"t3","data":{"id":"1abc","subreddit":"strollers",
             "title":"Big stroller after a year?","selftext":"How is it?","is_self":true,"url":"",
             "author":"john_doe","score":120,"num_comments":3,"created_utc":1724752800.0,
             "permalink":"/r/strollers/comments/1abc/big/","over_18":false}}]}},
            {"kind":"Listing","data":{"children":[
              {"kind":"t1","data":{"author":"jane_doe","body":"The wheel\n\nsqueaks.","score":40,
               "created_utc":1727431200.0,"permalink":"/r/strollers/comments/1abc/big/c1/","depth":0,
               "replies":{"kind":"Listing","data":{"children":[
                 {"kind":"t1","data":{"author":"john_doe","body":"Ours too.","score":5,"created_utc":1727434800.0,
                  "permalink":"/r/strollers/comments/1abc/big/c2/","depth":1,"replies":""}},
                 {"kind":"more","data":{"count":4,"depth":1,"children":["c5","c6"]}}
               ]}}}},
              {"kind":"t1","data":{"author":"jack_doe","body":"Never had a problem.","score":3,
               "created_utc":1727438400.0,"permalink":"/r/strollers/comments/1abc/big/c3/","depth":0,"replies":""}}
            ]}}
        ]"#;
        let found = Found::new(
            ThreadId::new("1abc").unwrap(),
            "strollers",
            "Big stroller after a year?",
            3,
            false,
        );

        let thread = serde_json::from_str::<ThreadIn>(thread).unwrap().thread(&found).unwrap();
        let read = thread.messages().iter().map(|message| {
            (
                message.depth(),
                message.author(),
                message.text(),
                message.month(),
                message.url(),
            )
        });

        assert_eq!(
            read.collect::<Vec<_>>(),
            [
                (
                    0,
                    "john_doe",
                    "How is it?",
                    "Aug 2024".to_owned(),
                    "https://www.reddit.com/r/strollers/comments/1abc/big/"
                ),
                (
                    1,
                    "jane_doe",
                    "The wheel squeaks.",
                    "Sep 2024".to_owned(),
                    "https://www.reddit.com/r/strollers/comments/1abc/big/c1/"
                ),
                (
                    2,
                    "john_doe",
                    "Ours too.",
                    "Sep 2024".to_owned(),
                    "https://www.reddit.com/r/strollers/comments/1abc/big/c2/"
                ),
                (
                    1,
                    "jack_doe",
                    "Never had a problem.",
                    "Sep 2024".to_owned(),
                    "https://www.reddit.com/r/strollers/comments/1abc/big/c3/"
                ),
            ]
        );
    }
}
