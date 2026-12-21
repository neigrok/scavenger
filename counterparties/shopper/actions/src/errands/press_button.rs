use shopper_domain::candidate::Mark;
use shopper_domain::errand::{Errand, ErrandId, Stage};
use shopper_domain::fact::Fact;
use shopper_domain::message::MessageId;
use shopper_domain::watch::Watch;
use time::OffsetDateTime;

use crate::chat::{Button, Chat, ChatError, PressId};
use crate::errands::take_fact::TakeFact;
use crate::repositories::{
    Batches, ErrandRepository, LiveMessageRepository, ShowingRepository, StoreError,
};

#[derive(Debug, thiserror::Error)]
pub enum PressButtonError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Chat(#[from] ChatError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressed {
    Stopped(ErrandId),
    // its errand had ended before it was pressed
    TooLate(ErrandId),
    Marked(ErrandId, Mark),
    Watched(ErrandId),
    // it was watched already, and stays as it was
    AlreadyWatched(ErrandId),
    // a question, or a stopped errand, has nothing to look out for
    Unwatchable(ErrandId),
    Unwatched(ErrandId),
    // a button of a message the shopper no longer knows
    Unknown,
}

// does what a button was pressed for, then tells whoever pressed it: what a message shows is known by its number
pub struct PressButton<'a> {
    live_messages: &'a dyn LiveMessageRepository,
    showings: &'a dyn ShowingRepository,
    errands: &'a dyn ErrandRepository,
    take_fact: TakeFact<'a>,
    chat: &'a dyn Chat,
}

impl<'a> PressButton<'a> {
    pub fn new(
        live_messages: &'a dyn LiveMessageRepository,
        showings: &'a dyn ShowingRepository,
        errands: &'a dyn ErrandRepository,
        batches: &'a dyn Batches,
        chat: &'a dyn Chat,
    ) -> Self {
        Self {
            live_messages,
            showings,
            errands,
            take_fact: TakeFact::new(errands, batches),
            chat,
        }
    }

    pub async fn run(
        &self,
        press: &PressId,
        message: MessageId,
        button: Button,
        now: OffsetDateTime,
    ) -> Result<Pressed, PressButtonError> {
        let pressed = match button {
            Button::Stop => match self.live_messages.find(message).await? {
                Some(live) => {
                    let errand = self.take_fact.run(live.errand(), &Fact::Stopped, now).await?;

                    match errand.as_ref().map(Errand::stage) {
                        Some(Stage::Stopped) => Pressed::Stopped(live.errand()),
                        Some(
                            Stage::Researching
                            | Stage::Searching { .. }
                            | Stage::Sifting(_)
                            | Stage::Comparing(..)
                            | Stage::Answering(..)
                            | Stage::Answered(_),
                        ) => Pressed::TooLate(live.errand()),
                        None => Pressed::Unknown,
                    }
                }
                None => Pressed::Unknown,
            },
            Button::Mark { candidate, mark } => {
                let showing = self.showings.find(message).await?;

                match showing.filter(|showing| showing.candidates().contains(&candidate)) {
                    Some(showing) => {
                        let marked = Fact::Marked { candidate, mark };
                        self.take_fact.run(showing.errand(), &marked, now).await?;

                        Pressed::Marked(showing.errand(), mark)
                    }
                    None => Pressed::Unknown,
                }
            }
            // a watch that is on stays as it is: pressed twice, it would ask everywhere anew
            Button::Watch => {
                let live = self.live_messages.find(message).await?;
                let showing = self.showings.find(message).await?;
                let id = live.map(|live| live.errand()).or(showing.map(|showing| showing.errand()));
                let errand = match id {
                    Some(id) => self.errands.find(id).await?,
                    None => None,
                };

                match errand {
                    None => Pressed::Unknown,
                    Some(errand) if errand.is_watched() => Pressed::AlreadyWatched(errand.id()),
                    Some(errand) if !errand.can_be_watched() => Pressed::Unwatchable(errand.id()),
                    Some(errand) => {
                        let watched = Fact::Watched {
                            until: now + Watch::USUAL,
                        };
                        self.take_fact.run(errand.id(), &watched, now).await?;

                        Pressed::Watched(errand.id())
                    }
                }
            }
            Button::Unwatch => match self.live_messages.find(message).await? {
                Some(live) => {
                    self.take_fact.run(live.errand(), &Fact::Unwatched, now).await?;

                    Pressed::Unwatched(live.errand())
                }
                None => Pressed::Unknown,
            },
        };

        let watched = format!(
            "I'll tell you of anything better that comes up, for {} days",
            Watch::USUAL.whole_days()
        );
        let notice = match pressed {
            Pressed::Stopped(_) => "Stopped",
            Pressed::TooLate(_) => "It had finished already",
            Pressed::Marked(_, Mark::Liked) => "Noted: you like it",
            Pressed::Marked(_, Mark::Disliked) => "Noted: not this one",
            Pressed::Watched(_) => &watched,
            Pressed::AlreadyWatched(_) => "I'm watching for it already",
            Pressed::Unwatchable(_) => "There's nothing here to watch for",
            Pressed::Unwatched(_) => "I've stopped watching for it",
            Pressed::Unknown => "I no longer know what this message showed",
        };
        self.chat.answer_press(press, notice).await?;

        Ok(pressed)
    }
}

#[cfg(test)]
mod tests {
    use shopper_domain::batch::Write;
    use shopper_domain::candidate::{CandidateNumber, Find, FindingPlace, ItemId};
    use shopper_domain::message::MessageNumber;
    use shopper_domain::people::TelegramId;
    use shopper_domain::search::CounterpartyId;
    use shopper_domain::showing::{LiveMessage, Showing};

    use super::*;
    use crate::testing::{FakeChat, FakeErrands, errand};

    #[tokio::test]
    async fn a_press_does_what_its_message_is_about_and_nobody_presses_for_someone_else() {
        let errands = FakeErrands::new();
        let chat = FakeChat::new();
        let sofa = errand(100, 1, &["sofa"]);
        let now = sofa.started_at();
        let bot = TelegramId::new(1);
        let john = sofa.person();
        let jane = TelegramId::new(200);
        let message = |person, number| MessageId::new(bot, person, MessageNumber::new(number));
        let live = message(john, 501);
        let picks = message(john, 502);
        let first = CandidateNumber::new(1);

        let id = sofa.id();
        let (sofa, batch) = sofa.started().into_parts();
        errands.commit(&batch).await.unwrap();
        crate::repositories::LiveMessageRepository::put(&errands, &LiveMessage::new(id, live))
            .await
            .unwrap();
        let shop = CounterpartyId::new("big-shop");
        let place = FindingPlace::new(sofa.searches()[0].order(), 1);
        let item = ItemId::found(&shop, None, place);
        let found = Fact::Found(Find::new(item, shop, place, "Grey sofa", None));
        let mut batch = sofa.told(&found, now).batch().clone();
        batch.write(Write::Showing(Showing::new(picks, id, vec![first])));
        errands.commit(&batch).await.unwrap();

        let press_button = PressButton::new(&errands, &errands, &errands, &errands, &chat);
        let dislike = |candidate| Button::Mark {
            candidate,
            mark: Mark::Disliked,
        };
        for (press, message, button) in [
            ("jane stops", message(jane, 501), Button::Stop),
            (
                "john stops in another bot",
                MessageId::new(TelegramId::new(2), john, MessageNumber::new(501)),
                Button::Stop,
            ),
            ("john dislikes", picks, dislike(first)),
            (
                "john dislikes another",
                picks,
                dislike(CandidateNumber::new(2)),
            ),
            ("john stops", live, Button::Stop),
            ("john stops again", live, Button::Stop),
        ] {
            let press = PressId::new(press);
            press_button.run(&press, message, button, now).await.unwrap();
        }

        let open = ErrandRepository::recent(&errands, john, 10).await.unwrap();
        let open = open.iter().map(|errand| (errand.stage(), errand.candidates()[0].mark()));
        assert_eq!(
            open.collect::<Vec<_>>(),
            [(&Stage::Stopped, Some(Mark::Disliked))]
        );
        assert_eq!(
            chat.done().await,
            [
                "jane stops: I no longer know what this message showed",
                "john stops in another bot: I no longer know what this message showed",
                "john dislikes: Noted: not this one",
                "john dislikes another: I no longer know what this message showed",
                "john stops: Stopped",
                "john stops again: Stopped",
            ]
        );
    }
}
