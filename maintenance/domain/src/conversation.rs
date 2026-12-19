use thiserror::Error;

use crate::command::Commands;
use crate::ids::{ChatMessage, SaidId};
use crate::question::{Answered, Question, Unanswerable};
use crate::said::{Said, What};

// what the operator wrote in their chat with the bot
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wrote {
    message: ChatMessage,
    text: String,
    replying_to: Option<ChatMessage>,
}

impl Wrote {
    pub fn new(message: ChatMessage, text: &str, replying_to: Option<ChatMessage>) -> Self {
        Self {
            message,
            text: text.to_owned(),
            replying_to,
        }
    }

    pub fn message(&self) -> ChatMessage {
        self.message
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn replying_to(&self) -> Option<ChatMessage> {
        self.replying_to
    }
}

// what the operator's words come to
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reading {
    Answered(Answered),
    // a command, said to the client that named it
    Commanded(Said),
    // the bot's own /help
    Help,
    UnknownCommand(String),
    Unplaced(Unplaced),
}

// words that answer nothing, and why, as the bot tells the operator
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum Unplaced {
    #[error("Nothing is asked of you now.")]
    NothingAsked,
    #[error("{0} questions wait for words: reply to the one you answer.")]
    SeveralAsked(usize),
    #[error("The message you replied to asks nothing.")]
    NotAQuestion,
    #[error("That question can't take your words: {0}.")]
    Unanswerable(Unanswerable),
}

// the operator's words, read against the question they reply to, the questions open for words and the commands known
pub struct Conversation<'a> {
    replied: Option<&'a Question>,
    open: &'a [Question],
    commands: &'a Commands,
}

impl<'a> Conversation<'a> {
    pub fn new(
        replied: Option<&'a Question>,
        open: &'a [Question],
        commands: &'a Commands,
    ) -> Self {
        Self {
            replied,
            open,
            commands,
        }
    }

    pub fn read(&self, wrote: &Wrote) -> Reading {
        let text = wrote.text.trim();

        if let Some(command) = text.strip_prefix('/') {
            let (name, words) = command.split_once(char::is_whitespace).unwrap_or((command, ""));
            // in a group the bot is written to as /status@its_name
            let name = name.split('@').next().unwrap_or_default().to_lowercase();
            if Commands::is_own(&name) {
                return Reading::Help;
            }

            let Some(found) = self.commands.find(&name) else {
                return Reading::UnknownCommand(name);
            };
            let what = What::Command {
                name: found.name().clone(),
                words: words.trim().to_owned(),
            };

            return Reading::Commanded(Said::new(
                SaidId::commanded(wrote.message),
                found.client().clone(),
                what,
            ));
        }

        // a reply answers the question replied to; words alone, the one question waiting for words
        let answered = match (wrote.replying_to, self.replied, self.open) {
            (Some(_), Some(question), _) => question.clone().answered_in_words(text),
            (Some(_), None, _) => return Reading::Unplaced(Unplaced::NotAQuestion),
            (None, _, [only]) => only.clone().answered_in_words(text),
            (None, _, []) => return Reading::Unplaced(Unplaced::NothingAsked),
            (None, _, several) => return Reading::Unplaced(Unplaced::SeveralAsked(several.len())),
        };

        match answered {
            Ok(answered) => Reading::Answered(answered),
            Err(unanswerable) => Reading::Unplaced(Unplaced::Unanswerable(unanswerable)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{ClientId, CommandName, QuestionKey};
    use crate::question::Form;

    fn asked(key: &str, shown: i64, form: Form) -> Question {
        let telegram = ClientId::new("telegram");
        let key = QuestionKey::new(key).unwrap();

        Question::new(telegram, key, "The login code?", form).shown_as(ChatMessage::new(shown))
    }

    fn answer_of(reading: &Reading) -> Option<(&str, Option<&str>)> {
        match reading {
            Reading::Answered(answered) => {
                Some((answered.question().key().as_str(), answered.shown_answer()))
            }
            Reading::Commanded(_)
            | Reading::Help
            | Reading::UnknownCommand(_)
            | Reading::Unplaced(_) => None,
        }
    }

    #[test]
    fn words_answer_the_question_they_reply_to_or_the_only_one_waiting_and_a_slash_makes_a_command()
    {
        let telegram = ClientId::new("telegram");
        let commands = Commands::new(
            Commands::default()
                .registered(
                    &telegram,
                    &[(
                        CommandName::new("search").unwrap(),
                        "finds posts".to_owned(),
                    )],
                )
                .unwrap(),
        );
        let code = asked("code-1", 10, Form::Written { secret: false });
        let password = asked("password-1", 20, Form::Written { secret: false });
        let access = asked(
            "access-100",
            30,
            Form::Chosen {
                choices: vec!["Let in".to_owned()],
            },
        );
        let both = [code.clone(), password.clone()];
        let only_code = [code.clone()];

        let wrote = |text: &str, replying_to: Option<i64>| {
            Wrote::new(
                ChatMessage::new(99),
                text,
                replying_to.map(ChatMessage::new),
            )
        };
        let replied = Conversation::new(Some(&password), &both, &commands)
            .read(&wrote(" hunter2 ", Some(20)));
        let alone = Conversation::new(None, &only_code, &commands).read(&wrote("12345", None));
        let unsure = Conversation::new(None, &both, &commands).read(&wrote("12345", None));
        let nothing = Conversation::new(None, &[], &commands).read(&wrote("hello", None));
        let to_a_note = Conversation::new(None, &both, &commands).read(&wrote("ok", Some(5)));
        let to_buttons =
            Conversation::new(Some(&access), &[], &commands).read(&wrote("yes", Some(30)));
        let command = Conversation::new(None, &both, &commands)
            .read(&wrote("/search@scavenger_bot big  stroller", None));
        let help = Conversation::new(None, &[], &commands).read(&wrote("/start", None));
        let unknown = Conversation::new(None, &[], &commands).read(&wrote("/Restart", None));

        assert_eq!(answer_of(&replied), Some(("password-1", Some("hunter2"))));
        assert_eq!(answer_of(&alone), Some(("code-1", Some("12345"))));
        assert_eq!(unsure, Reading::Unplaced(Unplaced::SeveralAsked(2)));
        assert_eq!(nothing, Reading::Unplaced(Unplaced::NothingAsked));
        assert_eq!(to_a_note, Reading::Unplaced(Unplaced::NotAQuestion));
        assert_eq!(
            to_buttons,
            Reading::Unplaced(Unplaced::Unanswerable(Unanswerable::ByButton))
        );
        assert_eq!(
            command,
            Reading::Commanded(Said::new(
                SaidId::commanded(ChatMessage::new(99)),
                telegram,
                What::Command {
                    name: CommandName::new("search").unwrap(),
                    words: "big  stroller".to_owned(),
                },
            ))
        );
        assert_eq!(help, Reading::Help);
        assert_eq!(unknown, Reading::UnknownCommand("restart".to_owned()));
    }
}
