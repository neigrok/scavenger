use std::collections::HashMap;

use shopper_domain::errand::{Errand, ErrandId};
use shopper_domain::people::TelegramId;
use shopper_domain::progress::Progress;
use shopper_domain::showing::LiveMessage;

use crate::chat::{Chat, ChatError};
use crate::repositories::{ErrandRepository, LiveMessageRepository, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum PaintErrandsError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Chat(#[from] ChatError),
}

// what each live message shows, as drawn since the shopper started: after a restart each is drawn once more
#[derive(Default)]
pub struct Drawn {
    progress: HashMap<ErrandId, Progress>,
    // the errands drawn, the latest last
    order: Vec<ErrandId>,
}

impl Drawn {
    pub fn new() -> Self {
        Self::default()
    }

    fn keep(&mut self, errand: ErrandId, progress: Progress) {
        self.order.retain(|drawn| *drawn != errand);
        self.order.push(errand);
        self.progress.insert(errand, progress);
    }

    // how long ago an errand was drawn, among the others: none was drawn longest ago
    fn turn(&self, errand: ErrandId) -> Option<usize> {
        self.order.iter().position(|drawn| *drawn == errand)
    }
}

// keeps a person's live messages like their errands, one message at a time: an errand without one gets it first, then
// the one drawn longest ago
pub struct PaintErrands<'a> {
    errands: &'a dyn ErrandRepository,
    live_messages: &'a dyn LiveMessageRepository,
    chat: &'a dyn Chat,
}

impl<'a> PaintErrands<'a> {
    pub fn new(
        errands: &'a dyn ErrandRepository,
        live_messages: &'a dyn LiveMessageRepository,
        chat: &'a dyn Chat,
    ) -> Self {
        Self {
            errands,
            live_messages,
            chat,
        }
    }

    // draws the next message that no longer shows how its errand is going, and says whether there was one
    pub async fn run(
        &self,
        person: TelegramId,
        drawn: &mut Drawn,
    ) -> Result<bool, PaintErrandsError> {
        let mut errands = self.errands.open(person).await?;
        for live in self.live_messages.unsettled(person).await? {
            if errands.iter().all(|errand| errand.id() != live.errand())
                && let Some(ended) = self.errands.find(live.errand()).await?
            {
                errands.push(ended);
            }
        }
        errands.sort_by_key(|errand| drawn.turn(errand.id()));

        for errand in errands {
            let progress = Progress::new(&errand);
            if drawn.progress.get(&errand.id()) == Some(&progress) {
                continue;
            }

            if self.draw(&errand, &progress).await? {
                drawn.keep(errand.id(), progress);
                return Ok(true);
            }
        }

        Ok(false)
    }

    // an errand whose message was drawn for the last time goes on in a new one, below what was said since
    async fn draw(&self, errand: &Errand, progress: &Progress) -> Result<bool, PaintErrandsError> {
        let live = self.live_messages.by_errand(errand.id()).await?;

        let live = match live.filter(|live| !live.is_settled()) {
            Some(live) if live.message().bot() == self.chat.bot() => {
                match self.chat.redraw_progress(&live, progress).await {
                    Ok(()) => {}
                    // its person deleted it: the errand goes on, and its answer still comes
                    Err(ChatError::Refused { .. }) => {}
                    Err(error @ (ChatError::Unavailable { .. } | ChatError::Flooded { .. })) => {
                        return Err(error.into());
                    }
                }

                live
            }
            // only the bot that sent a message can change it: one the shopper no longer talks through leaves it as it
            // was, and an errand that ended there tells its end in its answer
            Some(live) if progress.is_over() => {
                self.live_messages.put(&live.with_settled(true)).await?;
                return Ok(false);
            }
            None if progress.is_over() => return Ok(false),
            Some(_) | None => {
                let message = self.chat.show_progress(errand.person(), progress).await?;

                LiveMessage::new(errand.id(), message)
            }
        };
        self.live_messages.put(&live.with_settled(progress.is_over())).await?;

        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use shopper_domain::fact::Fact;
    use shopper_domain::goal::{GoalChange, NewWant, Terms};
    use shopper_domain::message::{MessageId, MessageNumber};
    use shopper_domain::search::CounterpartyId;
    use shopper_domain::step::Work;
    use time::Duration;

    use super::*;
    use crate::errands::take_fact::TakeFact;
    use crate::repositories::Batches;
    use crate::testing::{FakeChat, FakeErrands, errand};

    #[tokio::test]
    async fn each_errand_is_drawn_when_it_changed_the_longest_waiting_first_and_for_the_last_time_once()
     {
        let errands = FakeErrands::new();
        let chat = FakeChat::new();
        let paint = PaintErrands::new(&errands, &errands, &chat);
        let john = TelegramId::new(100);
        let sofa = errand(100, 1, &["sofa"]);
        let bike = errand(100, 2, &["bike"]);
        for errand in [&sofa, &bike] {
            errands.commit(errand.clone().started().batch()).await.unwrap();
        }

        let mut drawn = Drawn::new();
        while paint.run(john, &mut drawn).await.unwrap() {}

        // both change, and the sofa was drawn before the bike
        let take_fact = TakeFact::new(&errands, &errands);
        for errand in [&bike, &sofa] {
            let order = errand.id().order(&errand.goal().wants()[0]);
            let counterparties = vec![(CounterpartyId::new("big-shop"), "Big shop".to_owned())];
            let asked = Fact::Asked {
                order,
                counterparties,
            };
            take_fact.run(errand.id(), &asked, errand.started_at()).await.unwrap();
        }
        while paint.run(john, &mut drawn).await.unwrap() {}

        take_fact.run(bike.id(), &Fact::Stopped, bike.started_at()).await.unwrap();
        while paint.run(john, &mut drawn).await.unwrap() {}

        // after a restart what goes on is drawn once more, and what ended isn't
        let mut drawn = Drawn::new();
        while paint.run(john, &mut drawn).await.unwrap() {}

        assert_eq!(
            chat.done().await,
            [
                "to 100: sofa, Searching, 0 found",
                "to 100: bike, Searching, 0 found",
                "501 now: sofa, Searching, 0 found",
                "502 now: bike, Searching, 0 found",
                "502 now: bike, Stopped, 0 found",
                "501 now: sofa, Searching, 0 found",
            ]
        );
    }

    #[tokio::test]
    async fn an_errand_that_goes_on_after_its_answer_gets_a_message_of_its_own_again() {
        let errands = FakeErrands::new();
        let chat = FakeChat::new();
        let paint = PaintErrands::new(&errands, &errands, &chat);
        let john = TelegramId::new(100);
        let sofa = errand(100, 1, &["sofa"]);
        errands.commit(sofa.clone().started().batch()).await.unwrap();

        let mut drawn = Drawn::new();
        paint.run(john, &mut drawn).await.unwrap();
        let take_fact = TakeFact::new(&errands, &errands);
        let late = sofa.started_at() + Duration::minutes(3);
        take_fact.run(sofa.id(), &Fact::TimePassed, late).await.unwrap();
        let nothing = take_fact
            .run(
                sofa.id(),
                &Fact::Failed(Work::Answer {
                    revision: 1,
                    round: 0,
                }),
                late,
            )
            .await
            .unwrap()
            .unwrap();
        while paint.run(john, &mut drawn).await.unwrap() {}

        let change = GoalChange {
            added: vec![NewWant::new(
                "armchair",
                Terms::new(r#"{"want":"armchair"}"#),
            )],
            ..GoalChange::default()
        };
        errands.commit(nothing.changed(&change, late).unwrap().batch()).await.unwrap();
        while paint.run(john, &mut drawn).await.unwrap() {}

        let live = errands.live_messages().await;
        let live = live.iter().map(|live| (live.message().number().value(), live.is_settled()));
        assert_eq!(live.collect::<Vec<_>>(), [(502, false)]);
        assert_eq!(
            chat.done().await,
            [
                "to 100: sofa, Searching, 0 found",
                "501 now: sofa, NothingFound, 0 found",
                "to 100: sofa, Searching, 0 found",
            ]
        );
    }

    #[tokio::test]
    async fn an_errand_drawn_by_a_bot_no_longer_talked_through_is_drawn_anew_unless_it_ended() {
        let errands = FakeErrands::new();
        let chat = FakeChat::new();
        let paint = PaintErrands::new(&errands, &errands, &chat);
        let john = TelegramId::new(100);
        let sofa = errand(100, 1, &["sofa"]);
        let bike = errand(100, 2, &["bike"]);
        for errand in [&sofa, &bike] {
            errands.commit(errand.clone().started().batch()).await.unwrap();
        }

        let old_bot = |number| MessageId::new(TelegramId::new(2), john, MessageNumber::new(number));
        crate::repositories::LiveMessageRepository::put(
            &errands,
            &LiveMessage::new(sofa.id(), old_bot(40)),
        )
        .await
        .unwrap();
        crate::repositories::LiveMessageRepository::put(
            &errands,
            &LiveMessage::new(bike.id(), old_bot(41)),
        )
        .await
        .unwrap();
        let take_fact = TakeFact::new(&errands, &errands);
        take_fact.run(bike.id(), &Fact::Stopped, bike.started_at()).await.unwrap();

        let mut drawn = Drawn::new();
        while paint.run(john, &mut drawn).await.unwrap() {}

        let live = errands.live_messages().await;
        let live = live.iter().map(|live| {
            let message = live.message();
            (
                message.bot().value(),
                message.number().value(),
                live.is_settled(),
            )
        });
        assert_eq!(live.collect::<Vec<_>>(), [(1, 501, false), (2, 41, true)]);
        assert_eq!(chat.done().await, ["to 100: sofa, Searching, 0 found"]);
    }
}
