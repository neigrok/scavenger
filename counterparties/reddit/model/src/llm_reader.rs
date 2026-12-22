use async_trait::async_trait;
use counterparty_domain::report::{Inquiry, Report};
use llm::{Llm, Prompt};
use reddit_actions::reader::{ReadError, Reader};
use reddit_domain::read::ThreadsRead;
use reddit_domain::search::Query;

use crate::answers::{AnsweredIn, SearchesIn};

const SEARCHING: &str = include_str!("searching.md");
const REPORTING: &str = include_str!("reporting.md");

pub struct LlmReader<'a> {
    model: &'a dyn Llm,
}

impl<'a> LlmReader<'a> {
    pub fn new(model: &'a dyn Llm) -> Self {
        Self { model }
    }

    // the thing and its questions by number, as both prompts give them
    pub fn asked(inquiry: &Inquiry) -> String {
        let questions = inquiry
            .questions()
            .iter()
            .zip(1..)
            .map(|(question, number)| format!("{number}. {question}"))
            .collect::<Vec<_>>();

        format!(
            "The thing: {}\n\nQuestions:\n{}",
            inquiry.about(),
            questions.join("\n")
        )
    }

    // each thread by its number, with where it is, and each message by its number, a reply indented under what it
    // answers
    pub fn shown(read: &ThreadsRead) -> String {
        let threads = read.threads().iter().zip(1..).map(|(thread, number)| {
            let post = thread.post();
            let messages = thread.messages().iter().zip(1..).map(|(message, number)| {
                format!(
                    "{}[{number}] u/{}, {} points, {}: {}",
                    "  ".repeat(message.depth()),
                    message.author(),
                    message.score(),
                    message.month(),
                    message.text()
                )
            });

            format!(
                "Thread {number}: \"{}\" in r/{}\n{}",
                post.title(),
                post.subreddit(),
                messages.collect::<Vec<_>>().join("\n")
            )
        });

        threads.collect::<Vec<_>>().join("\n\n")
    }
}

#[async_trait]
impl Reader for LlmReader<'_> {
    async fn searches(&self, inquiry: &Inquiry) -> Result<Vec<Query>, ReadError> {
        let prompt = Prompt::new(
            SEARCHING.to_owned(),
            String::new(),
            Self::asked(inquiry),
            SearchesIn::schema(),
        );

        let answer =
            self.model.answer(&prompt).await.map_err(|error| ReadError::new(&error.to_string()))?;
        let searches = serde_json::from_str::<SearchesIn>(&answer).map_err(|error| {
            ReadError::new(&format!("the model's searches are not the schema: {error}"))
        })?;

        Ok(searches.queries())
    }

    async fn report(&self, inquiry: &Inquiry, read: &ThreadsRead) -> Result<Report, ReadError> {
        // the threads first and the questions last, so that the model reads what it answers, and the language it
        // answers in, right before it writes
        let prompt = Prompt::new(
            REPORTING.to_owned(),
            String::new(),
            format!(
                "Threads:\n\n{}\n\n{}",
                Self::shown(read),
                Self::asked(inquiry)
            ),
            AnsweredIn::schema(inquiry.questions().len()),
        );

        let answer =
            self.model.answer(&prompt).await.map_err(|error| ReadError::new(&error.to_string()))?;
        let answered = serde_json::from_str::<AnsweredIn>(&answer).map_err(|error| {
            ReadError::new(&format!("the model's answer is not the schema: {error}"))
        })?;

        let report = Report::new(inquiry, &answered.proposed(), read)?;

        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use counterparty_domain::report::Claim;
    use llm::LlmError;
    use reddit_domain::thread::{Message, Post, RedditId, Reply, Thread};
    use time::macros::datetime;

    use super::*;

    struct ScriptedModel {
        answer: &'static str,
        asked: Mutex<Vec<String>>,
    }

    impl ScriptedModel {
        fn new(answer: &'static str) -> Self {
            Self {
                answer,
                asked: Mutex::default(),
            }
        }
    }

    #[async_trait]
    impl Llm for ScriptedModel {
        async fn answer(&self, prompt: &Prompt) -> Result<String, LlmError> {
            self.asked.lock().unwrap().push(prompt.input().to_owned());

            Ok(self.answer.to_owned())
        }
    }

    #[tokio::test]
    async fn the_model_names_a_community_for_each_search_and_one_without_is_passed_over() {
        let model = ScriptedModel::new(
            r#"{"searches":[
                {"subreddit":"r/strollers","words":"recall"},
                {"subreddit":"","words":"big stroller"},
                {"subreddit":"dubai","words":"stroller repair"}
            ]}"#,
        );
        let inquiry = Inquiry::new("Big stroller", &["Was it recalled?".to_owned()]);

        let queries = LlmReader::new(&model).searches(&inquiry).await.unwrap();

        assert_eq!(
            queries,
            [
                Query::new("strollers", "recall").unwrap(),
                Query::new("dubai", "stroller repair").unwrap(),
            ]
        );
        assert_eq!(
            *model.asked.lock().unwrap(),
            ["The thing: Big stroller\n\nQuestions:\n1. Was it recalled?"]
        );
    }

    #[tokio::test]
    async fn the_model_reads_the_questions_by_number_and_the_threads_by_their_messages_and_claims_come_back_to_them()
     {
        let model = ScriptedModel::new(
            r#"{"1":{"claims":[],"in_short":""},"2":{"claims":[
                {"thread":1,"message":3,"says":"The wheel squeaks.","who":"an owner of a year, r/strollers"},
                {"thread":2,"message":1,"says":"The brake fails.","who":"an owner"}
            ],"in_short":"The wheel."}}"#,
        );
        let questions = ["Was it recalled?", "What breaks?"].map(str::to_owned);
        let inquiry = Inquiry::new("Big stroller", &questions);

        let id = |id: &str| RedditId::new(id).unwrap();
        let url = "https://www.reddit.com/r/strollers/comments/1abc/big/";
        let said = |author: &str, text: &str, score: i64, url: &str| {
            Message::new(author, text, score, datetime!(2024-08-27 10:00 UTC), url)
        };
        let post = Post::new(
            id("1abc"),
            "strollers",
            "Big stroller after a year?",
            false,
            3,
            said("john_doe", "How is it?", 20, url),
        );
        let replies = [
            Reply::new(
                id("c1"),
                id("1abc"),
                said(
                    "jane_doe",
                    "Has the wheel held up?",
                    10,
                    &format!("{url}c1/"),
                ),
            ),
            Reply::new(
                id("c2"),
                id("c1"),
                said("john_doe", "The wheel squeaks.", 5, &format!("{url}c2/")),
            ),
            Reply::new(
                id("c3"),
                id("1abc"),
                said("jack_doe", "Never had a problem.", 3, &format!("{url}c3/")),
            ),
        ];
        let read = ThreadsRead::new(vec![Thread::new(post, &replies)]);

        let report = LlmReader::new(&model).report(&inquiry, &read).await.unwrap();

        assert_eq!(
            *model.asked.lock().unwrap(),
            ["Threads:\n\n\
              Thread 1: \"Big stroller after a year?\" in r/strollers\n\
              [1] u/john_doe, 20 points, Aug 2024: How is it?\n  \
              [2] u/jane_doe, 10 points, Aug 2024: Has the wheel held up?\n    \
              [3] u/john_doe, 5 points, Aug 2024: The wheel squeaks.\n  \
              [4] u/jack_doe, 3 points, Aug 2024: Never had a problem.\n\n\
              The thing: Big stroller\n\nQuestions:\n1. Was it recalled?\n2. What breaks?"]
        );
        assert_eq!(report.answers()[0].claims(), []);
        assert_eq!(report.answers()[1].in_short(), Some("The wheel."));
        assert_eq!(
            report.answers()[1].claims(),
            [Claim::new(
                "The wheel squeaks.",
                "an owner of a year, r/strollers",
                Some("Aug 2024"),
                "https://www.reddit.com/r/strollers/comments/1abc/big/c2/"
            )]
        );
    }
}
