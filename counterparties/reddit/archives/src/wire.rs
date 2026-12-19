use reddit_domain::thread::{Message, Post, RedditId, Reply};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use time::OffsetDateTime;

// where a permalink is read
const SITE: &str = "https://www.reddit.com";

// what both archives answer with: what was asked for, or why not
#[derive(Deserialize)]
pub struct DataIn<T> {
    data: Option<T>,
    error: Option<String>,
}

impl<T> DataIn<T> {
    pub fn data(self) -> Option<T> {
        self.data
    }

    pub fn error(self) -> Option<String> {
        self.error
    }
}

impl DataIn<Vec<Value>> {
    // each item read on its own, so one an archive wrote oddly is passed over, and never the page with it
    pub fn items<Item: DeserializeOwned>(self) -> Vec<Item> {
        let items = self.data.unwrap_or_default().into_iter();

        items.filter_map(|item| serde_json::from_value(item).ok()).collect()
    }
}

// a time as the archives keep it: seconds since 1970, a number mostly, and in some older posts a string of one
#[derive(Default, Deserialize)]
#[serde(transparent)]
pub struct SecondsIn(Value);

impl SecondsIn {
    pub fn time(&self) -> Option<OffsetDateTime> {
        let seconds = match &self.0 {
            Value::Number(number) => number.as_f64()?,
            Value::String(text) => text.trim().parse::<f64>().ok()?,
            Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => return None,
        };

        OffsetDateTime::from_unix_timestamp(seconds as i64).ok()
    }
}

// a post as Reddit wrote it, which both archives keep as it was
#[derive(Deserialize)]
pub struct PostIn {
    id: String,
    subreddit: String,
    title: String,
    author: String,
    created_utc: SecondsIn,
    permalink: String,
    #[serde(default)]
    selftext: String,
    #[serde(default)]
    is_self: bool,
    #[serde(default)]
    url: String,
    #[serde(default)]
    score: i64,
    #[serde(default)]
    num_comments: u32,
    #[serde(default)]
    over_18: bool,
}

impl PostIn {
    // the post opens its thread with its text, or with its link when it is one; one whose id or time doesn't read is
    // passed over
    pub fn post(&self) -> Option<Post> {
        let id = RedditId::new(&self.id)?;
        let posted = self.created_utc.time()?;
        let text = match self.is_self {
            true => &self.selftext,
            false => &self.url,
        };
        let message = Message::new(
            &self.author,
            text,
            self.score,
            posted,
            &format!("{SITE}{}", self.permalink),
        );

        Some(Post::new(
            id,
            &self.subreddit,
            &self.title,
            self.over_18,
            self.num_comments,
            message,
        ))
    }
}

// a post's replies as counted now, by its id
#[derive(Deserialize)]
pub struct CountIn {
    id: String,
    num_comments: u32,
}

impl CountIn {
    // the post counted again, when it is the one counted
    pub fn recounted(counts: &[CountIn], post: &Post) -> Option<Post> {
        let count = counts.iter().find(|count| count.id == post.id().as_str())?;

        Some(post.clone().with_replies(count.num_comments))
    }
}

// a comment as Reddit wrote it; in a tree, a "more" of those left out reads as a comment of nothing, and is passed over
// by its kind
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct CommentIn {
    id: String,
    parent_id: String,
    author: String,
    body: String,
    score: i64,
    created_utc: SecondsIn,
    // in a tree: "" when it has none, else a listing of them
    replies: Value,
}

impl CommentIn {
    // a reply opens at its own address under the post's; what it answers is named "t1_…" for a comment, "t3_…" for
    // the post. One whose ids or time don't read is passed over
    pub fn reply(&self, post: &Post) -> Option<Reply> {
        let id = RedditId::new(&self.id)?;
        let parent = self.parent_id.trim_start_matches("t1_").trim_start_matches("t3_");
        let answers = RedditId::new(parent)?;
        let posted = self.created_utc.time()?;
        let url = format!("{}{}/", post.message().url(), self.id);

        Some(Reply::new(
            id,
            answers,
            Message::new(&self.author, &self.body, self.score, posted, &url),
        ))
    }
}

// a comment in a tree, as Reddit lists it, by its kind: "t1" a comment, "more" those left out
#[derive(Deserialize)]
pub struct ThingIn {
    kind: String,
    data: CommentIn,
}

#[derive(Deserialize)]
struct ListingIn {
    data: ChildrenIn,
}

#[derive(Deserialize)]
struct ChildrenIn {
    children: Vec<ThingIn>,
}

impl ThingIn {
    // every comment of a tree, however deep; a listing of replies that doesn't read is left out with what it holds, as
    // Reddit's "" for none is
    pub fn replies(tree: &[ThingIn], post: &Post) -> Vec<Reply> {
        let mut replies = Vec::new();

        for thing in tree.iter().filter(|thing| thing.kind == "t1") {
            replies.extend(thing.data.reply(post));

            if let Ok(listing) = serde_json::from_value::<ListingIn>(thing.data.replies.clone()) {
                replies.extend(ThingIn::replies(&listing.data.children, post));
            }
        }

        replies
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_post_reads_with_its_text_or_its_link_or_its_time_as_a_string_and_an_odd_one_is_passed_over_alone()
     {
        let searched = r#"{"data":[
            {"id":"1abc","subreddit":"strollers","title":"Big stroller after a year?","selftext":"How is it?",
             "is_self":true,"url":"https://www.reddit.com/r/strollers/comments/1abc/big/","author":"john_doe",
             "score":120,"num_comments":45,"created_utc":1724752800.0,"permalink":"/r/strollers/comments/1abc/big/",
             "over_18":false},
            {"id":"2abc","subreddit":"strollers","title":"A test","is_self":false,"url":"https://example.com/test",
             "author":"jane_doe","created_utc":"1724752800","permalink":"/r/strollers/comments/2abc/test/"},
            {"id":"NOT-AN-ID","subreddit":"strollers","title":"Odd","author":"jack_doe","created_utc":1724752800,
             "permalink":"/r/strollers/comments/x/odd/"},
            {"id":"3abc","subreddit":"strollers","title":null,"author":"jill_doe","created_utc":1724752800,
             "permalink":"/r/strollers/comments/3abc/untitled/"}
        ],"error":null}"#;

        let posts = serde_json::from_str::<DataIn<Vec<Value>>>(searched).unwrap().items::<PostIn>();
        let read = posts.iter().filter_map(PostIn::post).map(|post| {
            (
                post.id().as_str().to_owned(),
                post.message().text().to_owned(),
                post.message().url().to_owned(),
                post.message().month(),
            )
        });

        assert_eq!(
            read.collect::<Vec<_>>(),
            [
                (
                    "1abc".to_owned(),
                    "How is it?".to_owned(),
                    "https://www.reddit.com/r/strollers/comments/1abc/big/".to_owned(),
                    "Aug 2024".to_owned()
                ),
                (
                    "2abc".to_owned(),
                    "https://example.com/test".to_owned(),
                    "https://www.reddit.com/r/strollers/comments/2abc/test/".to_owned(),
                    "Aug 2024".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn a_tree_reads_as_every_comment_in_it_each_answering_its_parent_and_passing_over_those_left_out()
     {
        let tree = r#"{"data":[
            {"kind":"t1","data":{"id":"c1","parent_id":"t3_1abc","author":"jane_doe","body":"The wheel squeaks.",
             "score":40,"created_utc":1727431200,"replies":{"kind":"Listing","data":{"children":[
               {"kind":"t1","data":{"id":"c2","parent_id":"t1_c1","author":"john_doe","body":"Ours too.","score":5,
                "created_utc":1727434800,"replies":""}},
               {"kind":"more","data":{"count":4,"children":["c5","c6"]}}
             ]}}}},
            {"kind":"t1","data":{"id":"c3","parent_id":"t3_1abc","author":"jack_doe","body":"Never had a problem.",
             "score":3,"created_utc":1727438400,"replies":""}}
        ]}"#;
        let message = Message::new(
            "john_doe",
            "How is it?",
            120,
            OffsetDateTime::from_unix_timestamp(1724752800).unwrap(),
            "https://www.reddit.com/r/strollers/comments/1abc/big/",
        );
        let post = Post::new(
            RedditId::new("1abc").unwrap(),
            "strollers",
            "Big stroller?",
            false,
            3,
            message,
        );

        let tree = serde_json::from_str::<DataIn<Vec<Value>>>(tree).unwrap().items::<ThingIn>();
        let replies = ThingIn::replies(&tree, &post);

        assert_eq!(
            replies,
            [
                (
                    "c1",
                    "1abc",
                    "jane_doe",
                    "The wheel squeaks.",
                    40,
                    1727431200
                ),
                ("c2", "c1", "john_doe", "Ours too.", 5, 1727434800),
                (
                    "c3",
                    "1abc",
                    "jack_doe",
                    "Never had a problem.",
                    3,
                    1727438400
                ),
            ]
            .map(|(id, answers, author, text, score, posted)| {
                Reply::new(
                    RedditId::new(id).unwrap(),
                    RedditId::new(answers).unwrap(),
                    Message::new(
                        author,
                        text,
                        score,
                        OffsetDateTime::from_unix_timestamp(posted).unwrap(),
                        &format!("https://www.reddit.com/r/strollers/comments/1abc/big/{id}/"),
                    ),
                )
            })
        );
    }
}
