use async_trait::async_trait;
use counterparty_domain::report::{Inquiry, Report};
use llm::{Llm, Prompt};
use reddit_actions::reader::{ReadError, Reader};
use reddit_domain::read::ThreadsRead;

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
            let found = thread.found();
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
                "Thread {number}: \"{}\" in r/{}, {} replies\n{}",
                found.title(),
                found.subreddit(),
                found.replies(),
                messages.collect::<Vec<_>>().join("\n")
            )
        });

        threads.collect::<Vec<_>>().join("\n\n")
    }
}

#[async_trait]
impl Reader for LlmReader<'_> {
    async fn searches(&self, inquiry: &Inquiry) -> Result<Vec<String>, ReadError> {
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

        Ok(searches.searches().to_vec())
    }

    async fn report(&self, inquiry: &Inquiry, read: &ThreadsRead) -> Result<Report, ReadError> {
        let prompt = Prompt::new(
            REPORTING.to_owned(),
            String::new(),
            format!(
                "{}\n\nThreads:\n\n{}",
                Self::asked(inquiry),
                Self::shown(read)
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
    use reddit_domain::thread::{Found, Message, Thread, ThreadId};
    use time::macros::datetime;

    use super::*;

    #[derive(Default)]
    struct ScriptedModel {
        asked: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl Llm for ScriptedModel {
        async fn answer(&self, prompt: &Prompt) -> Result<String, LlmError> {
            self.asked.lock().unwrap().push(prompt.input().to_owned());

            Ok(r#"{"1":{"claims":[],"in_short":""},"2":{"claims":[
                {"thread":1,"message":3,"says":"The wheel squeaks.","who":"an owner of a year, r/strollers"},
                {"thread":2,"message":1,"says":"The brake fails.","who":"an owner"}
            ],"in_short":"The wheel."}}"#
                .to_owned())
        }
    }

    #[tokio::test]
    async fn the_model_reads_the_questions_by_number_and_the_threads_by_their_messages_and_claims_come_back_to_them()
     {
        let model = ScriptedModel::default();
        let questions = ["Was it recalled?", "What breaks?"].map(str::to_owned);
        let inquiry = Inquiry::new("Big stroller", &questions);
        let found = Found::new(
            ThreadId::new("1abc").unwrap(),
            "strollers",
            "Big stroller after a year?",
            12,
            false,
        );
        let url = "https://www.reddit.com/r/strollers/comments/1abc/big/";
        let said = |author: &str, text: &str, url: &str, depth: usize| {
            Message::new(
                author,
                text,
                10,
                datetime!(2024-08-27 10:00 UTC),
                url,
                depth,
            )
        };
        let replies = [
            said(
                "jane_doe",
                "Has the wheel held up?",
                &format!("{url}c1/"),
                1,
            ),
            said("john_doe", "The wheel squeaks.", &format!("{url}c2/"), 2),
        ];
        let thread = Thread::new(found, said("john_doe", "How is it?", url, 0), &replies);
        let read = ThreadsRead::new(vec![thread]);

        let report = LlmReader::new(&model).report(&inquiry, &read).await.unwrap();

        assert_eq!(
            *model.asked.lock().unwrap(),
            [
                "The thing: Big stroller\n\nQuestions:\n1. Was it recalled?\n2. What breaks?\n\nThreads:\n\n\
              Thread 1: \"Big stroller after a year?\" in r/strollers, 12 replies\n\
              [1] u/john_doe, 10 points, Aug 2024: How is it?\n  \
              [2] u/jane_doe, 10 points, Aug 2024: Has the wheel held up?\n    \
              [3] u/john_doe, 10 points, Aug 2024: The wheel squeaks."
            ]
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
