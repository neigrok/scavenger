use async_trait::async_trait;
use counterparty_domain::report::{Inquiry, Report};
use llm::{Llm, Prompt};
use youtube_actions::viewer::{ViewError, Viewer};
use youtube_domain::watched::Watched;

use crate::answers::{AnsweredIn, SearchesIn};

const SEARCHING: &str = include_str!("searching.md");
const REPORTING: &str = include_str!("reporting.md");

pub struct LlmViewer<'a> {
    model: &'a dyn Llm,
}

impl<'a> LlmViewer<'a> {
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

    // each video by its number, with what it is and each line of its transcript from its moment
    pub fn shown(watched: &Watched) -> String {
        let videos = watched.videos().iter().zip(1..).map(|(video, number)| {
            let found = video.found();
            let month = video.month().unwrap_or_else(|| "put up when unknown".to_owned());
            let length = found.length().map(|length| format!(", {} long", length.clock()));
            let views = found.views().map(|views| format!(", {views} views"));
            let lines = video
                .transcript()
                .lines()
                .iter()
                .map(|line| format!("[{}] {}", line.at().clock(), line.text()))
                .collect::<Vec<_>>();

            format!(
                "Video {number}: \"{}\" on {}, {month}{}{}\n{}",
                found.title(),
                found.channel(),
                length.unwrap_or_default(),
                views.unwrap_or_default(),
                lines.join("\n")
            )
        });

        videos.collect::<Vec<_>>().join("\n\n")
    }
}

#[async_trait]
impl Viewer for LlmViewer<'_> {
    async fn searches(&self, inquiry: &Inquiry) -> Result<Vec<String>, ViewError> {
        let prompt = Prompt::new(
            SEARCHING.to_owned(),
            String::new(),
            Self::asked(inquiry),
            SearchesIn::schema(),
        );

        let answer =
            self.model.answer(&prompt).await.map_err(|error| ViewError::new(&error.to_string()))?;
        let searches = serde_json::from_str::<SearchesIn>(&answer).map_err(|error| {
            ViewError::new(&format!("the model's searches are not the schema: {error}"))
        })?;

        Ok(searches.searches().to_vec())
    }

    async fn report(&self, inquiry: &Inquiry, watched: &Watched) -> Result<Report, ViewError> {
        // the videos first and the questions last, so that the model reads what it answers, and the language it
        // answers in, right before it writes
        let prompt = Prompt::new(
            REPORTING.to_owned(),
            String::new(),
            format!(
                "Videos:\n\n{}\n\n{}",
                Self::shown(watched),
                Self::asked(inquiry)
            ),
            AnsweredIn::schema(inquiry.questions().len()),
        );

        let answer =
            self.model.answer(&prompt).await.map_err(|error| ViewError::new(&error.to_string()))?;
        let answered = serde_json::from_str::<AnsweredIn>(&answer).map_err(|error| {
            ViewError::new(&format!("the model's answer is not the schema: {error}"))
        })?;

        let report = Report::new(inquiry, &answered.proposed(), watched)?;

        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use counterparty_domain::report::Claim;
    use llm::LlmError;
    use time::macros::date;
    use youtube_domain::transcript::{Caption, Transcript};
    use youtube_domain::video::{Found, Moment, Video, VideoId};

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
                {"video":1,"at":"4:12","says":"The wheel squeaks.","who":"an owner, John Doe"},
                {"video":2,"at":"0:10","says":"The brake fails.","who":"an owner"}
            ],"in_short":"The wheel."}}"#
                .to_owned())
        }
    }

    #[tokio::test]
    async fn the_model_reads_the_questions_by_number_and_the_videos_by_their_moments_and_claims_come_back_to_them()
     {
        let model = ScriptedModel::default();
        let questions = ["Was it recalled?", "What breaks?"].map(str::to_owned);
        let inquiry = Inquiry::new("Big stroller", &questions);
        let id = VideoId::new("AAAAAAAAAA1").unwrap();
        let found = Found::new(
            id,
            "Big stroller review",
            "John Doe",
            Some(Moment::new(600)),
            Some(1000),
        );
        let said = [
            Caption::new(Moment::new(3), "today the big stroller"),
            Caption::new(Moment::new(252), "the wheel squeaks"),
        ];
        let video = Video::new(found, Some(date!(2024 - 08 - 27)), Transcript::new(&said));
        let watched = Watched::new(vec![video]);

        let report = LlmViewer::new(&model).report(&inquiry, &watched).await.unwrap();

        assert_eq!(
            *model.asked.lock().unwrap(),
            ["Videos:\n\n\
              Video 1: \"Big stroller review\" on John Doe, Aug 2024, 10:00 long, 1000 views\n\
              [0:03] today the big stroller\n\
              [4:12] the wheel squeaks\n\n\
              The thing: Big stroller\n\nQuestions:\n1. Was it recalled?\n2. What breaks?"]
        );
        assert_eq!(report.answers()[0].claims(), []);
        assert_eq!(report.answers()[1].in_short(), Some("The wheel."));
        assert_eq!(
            report.answers()[1].claims(),
            [Claim::new(
                "The wheel squeaks.",
                "an owner, John Doe",
                Some("Aug 2024"),
                "https://www.youtube.com/watch?v=AAAAAAAAAA1&t=252s"
            )]
        );
    }
}
