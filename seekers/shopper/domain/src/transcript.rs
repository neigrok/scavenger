use crate::answer::Answer;
use crate::message::{Message, MessageNumber};

// a line of a person's chat with the shopper, as the agent reads it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line<'a> {
    Wrote(&'a Message),
    Answered(&'a Answer),
}

// a person's chat with the shopper as kept: what they wrote and what it answered, in the order of the talk
pub struct Transcript {
    messages: Vec<Message>,
    answers: Vec<Answer>,
}

impl Transcript {
    // how many of its newest lines the agent reads
    pub const SHOWN: usize = 40;

    pub fn new(messages: Vec<Message>, answers: Vec<Answer>) -> Self {
        Self { messages, answers }
    }

    // what the person wrote after the newest message an answer read
    pub fn waiting(&self) -> Vec<&Message> {
        let answered = self.answers.iter().map(Answer::answering).max();

        match answered {
            Some(answered) => {
                self.messages.iter().filter(|message| message.number() > answered).collect()
            }
            None => self.messages.iter().collect(),
        }
    }

    // the messages its person replied to
    pub fn replied_to(&self) -> Vec<MessageNumber> {
        self.messages.iter().filter_map(Message::replying_to).collect()
    }

    // its newest lines in the order of the talk
    pub fn lines(&self) -> Vec<Line<'_>> {
        let wrote = self.messages.iter().map(Line::Wrote);
        let answered = self.answers.iter().map(Line::Answered);
        let mut lines = wrote.chain(answered).collect::<Vec<_>>();

        // a message falls by its number, and an answer right after the newest message it read
        lines.sort_by_key(|line| match line {
            Line::Wrote(message) => (message.number(), 0),
            Line::Answered(answer) => (answer.answering(), 1),
        });

        let skipped = lines.len().saturating_sub(Self::SHOWN);
        lines.into_iter().skip(skipped).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::MessageNumber;
    use crate::people::TelegramId;

    #[test]
    fn a_transcript_reads_in_the_order_of_the_talk_and_waits_on_what_came_after_the_last_answer() {
        let john = TelegramId::new(100);
        let transcript = Transcript::new(
            vec![
                Message::new(john, MessageNumber::new(4), "Grey, please"),
                Message::new(john, MessageNumber::new(1), "A sofa"),
                Message::new(john, MessageNumber::new(2), "Under 500 AED"),
            ],
            vec![Answer::new(john, MessageNumber::new(2), "Which colour?")],
        );

        let lines = transcript
            .lines()
            .iter()
            .map(|line| match line {
                Line::Wrote(message) => format!("John: {}", message.text()),
                Line::Answered(answer) => format!("shopper: {}", answer.text()),
            })
            .collect::<Vec<_>>();
        let waiting = transcript.waiting().iter().map(|message| message.text()).collect::<Vec<_>>();

        assert_eq!(
            lines,
            [
                "John: A sofa",
                "John: Under 500 AED",
                "shopper: Which colour?",
                "John: Grey, please"
            ]
        );
        assert_eq!(waiting, ["Grey, please"]);
    }
}
