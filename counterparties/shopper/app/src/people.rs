use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use operator::Said;
use shopper_actions::people::ask_about_waiting::AskAboutWaiting;
use shopper_actions::people::judge_access::{JudgeAccess, Judged};
use shopper_domain::people::{Access, Person, TelegramId, Verdict};
use tokio::sync::{Notify, mpsc};
use tracing::{info, warn};

use crate::answer::Answering;
use crate::error::Error;
use crate::owner::AccessKey;
use crate::timing::Bell;

// how long an answer of the owner that couldn't be kept waits before it is tried again
const RETRYING: Duration = Duration::from_secs(5);

// each person's turns wait to be woken by their words, so one person's turn never holds up another's
#[derive(Default)]
pub struct Turns {
    wakes: Mutex<HashMap<TelegramId, Arc<Notify>>>,
}

impl Turns {
    pub fn new() -> Self {
        Self::default()
    }

    // someone served from now on, whose turns are woken by what they write
    pub fn open(&self, person: TelegramId) -> Arc<Notify> {
        let mut wakes = self.wakes.lock().unwrap_or_else(PoisonError::into_inner);

        wakes.entry(person).or_default().clone()
    }

    pub fn wake(&self, person: TelegramId) {
        let wakes = self.wakes.lock().unwrap_or_else(PoisonError::into_inner);

        if let Some(wake) = wakes.get(&person) {
            wake.notify_one();
        }
    }
}

// serves everyone let in, from the start and as the owner lets them in: their answers
pub async fn serve_people(
    let_in: Vec<Person>,
    mut admitted: mpsc::Receiver<Person>,
    answering: &Answering<'_>,
    bell: &Bell<'_>,
    turns: &Turns,
) -> Result<(), Error> {
    let serve = |person: Person| {
        let wake = turns.open(person.telegram());

        async move { answering.run(&person, &wake).await }
    };

    let mut serving = let_in.into_iter().map(serve).collect::<FuturesUnordered<_>>();

    loop {
        tokio::select! {
            Some(person) = admitted.recv() => serving.push(serve(person)),
            Some(()) = serving.next() => {}
            () = bell.stopped() => break,
        }
    }

    // a stop lets each person's turn under way finish, and its answer go out
    while let Some(()) = serving.next().await {}

    Ok(())
}

// a start asks the owner again about whoever waits, so no one waits on a question that was lost
pub async fn ask_about_waiting(ask_about_waiting: &AskAboutWaiting<'_>) -> Result<(), Error> {
    for (person, asked) in ask_about_waiting.run().await? {
        match asked {
            Ok(()) => info!(person = person.name(), "someone waits for the owner"),
            Err(error) => {
                warn!(person = person.name(), %error, "someone waits, and the owner can't be asked about them")
            }
        }
    }

    Ok(())
}

// takes the owner's answers as maintenance brings them: someone let in is served from then on
pub async fn judge(
    mut said: mpsc::Receiver<Said>,
    judge_access: &JudgeAccess<'_>,
    admitted: &mpsc::Sender<Person>,
    bell: &Bell<'_>,
) -> Result<(), Error> {
    loop {
        let said = tokio::select! {
            Some(said) = said.recv() => said,
            () = bell.stopped() => return Ok(()),
        };

        let (key, answer) = match said {
            Said::Answer { key, answer } => (key, answer),
            Said::Command(command) => {
                warn!(
                    command = command.name(),
                    "a command came, though the shopper names none"
                );
                continue;
            }
        };
        let Some(key) = AccessKey::parsed(&key) else {
            warn!("the owner answered a question the shopper doesn't ask");
            continue;
        };
        let Some(verdict) = Verdict::parsed(&answer) else {
            warn!("the owner's answer is neither to let in nor to turn away");
            continue;
        };

        // the owner answers once, so an answer that can't be kept is tried until it is
        let judged = loop {
            match judge_access.run(key.person(), verdict).await {
                Err(error) if !bell.is_stopping() => {
                    warn!(%error, "the owner's answer can't be kept yet");
                    bell.pause(RETRYING).await;
                }
                judged => break judged?,
            }
        };

        match judged {
            Judged::Done { person, told } => {
                if let Err(error) = told {
                    warn!(person = person.name(), %error, "a person can't be told what the owner said");
                }

                match person.access() {
                    Access::LetIn => {
                        info!(person = person.name(), "the owner let someone in");
                        if admitted.send(person).await.is_err() {
                            return Ok(());
                        }
                    }
                    Access::TurnedAway => {
                        info!(person = person.name(), "the owner turned someone away")
                    }
                    Access::Asked => unreachable!("a judged person asks no more"),
                }
            }
            Judged::NotAsked(error) => {
                info!(%error, "the owner answered for someone judged already")
            }
            Judged::Unknown => warn!("the owner answered for someone the shopper doesn't know"),
        }
    }
}
