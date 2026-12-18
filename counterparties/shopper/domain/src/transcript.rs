use crate::answer::Answer;
use crate::message::Message;

// a line of a person's chat with the shopper, as the agent reads it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line<'a> {
    Wrote(&'a Message),
    Answered(&'a Answer),
}

// a person's talk with the shopper as kept: what they wrote and what it answered, each in the order kept, which is the
// order of the talk over every bot it went through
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

    // what the person wrote after the message the newest answer read: all of it, when that message is older than any
    // kept here
    pub fn waiting(&self) -> Vec<&Message> {
        let read = self.answers.last().map(Answer::answering);
        let read = self.messages.iter().rposition(|message| Some(message.id()) == read);
        let unread = read.map_or(0, |read| read + 1);

        self.messages[unread..].iter().collect()
    }

    // its newest lines in the order of the talk: an answer right after the newest message it read, and one whose
    // message is older than any kept here first
    pub fn lines(&self) -> Vec<Line<'_>> {
        let older = self.answers.iter().filter(|answer| {
            self.messages.iter().all(|message| message.id() != answer.answering())
        });

        let mut lines = older.map(Line::Answered).collect::<Vec<_>>();
        for message in &self.messages {
            lines.push(Line::Wrote(message));

            let answers = self.answers.iter().filter(|answer| answer.answering() == message.id());
            lines.extend(answers.map(Line::Answered));
        }

        let skipped = lines.len().saturating_sub(Self::SHOWN);
        lines.into_iter().skip(skipped).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::{MessageId, MessageNumber};
    use crate::people::TelegramId;

    #[test]
    fn a_transcript_reads_in_the_order_kept_over_both_bots_and_waits_on_what_came_after_the_last_answer()
     {
        let john = TelegramId::new(100);
        let old_bot = |number| MessageId::new(TelegramId::new(1), john, MessageNumber::new(number));
        let new_bot = |number| MessageId::new(TelegramId::new(2), john, MessageNumber::new(number));
        let transcript = Transcript::new(
            vec![
                Message::new(old_bot(7), "A sofa"),
                Message::new(old_bot(8), "Under 500 AED"),
                Message::new(new_bot(1), "Grey, please"),
                Message::new(new_bot(3), "Or beige"),
            ],
            vec![
                Answer::new(old_bot(5), "Hi!"),
                Answer::new(old_bot(8), "Which colour?"),
            ],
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
                "shopper: Hi!",
                "John: A sofa",
                "John: Under 500 AED",
                "shopper: Which colour?",
                "John: Grey, please",
                "John: Or beige"
            ]
        );
        assert_eq!(waiting, ["Grey, please", "Or beige"]);
    }
}
