use std::collections::HashMap;

use counterparty::placing::port::Broker;
use shopper_domain::candidate::CandidateNumber;
use shopper_domain::errand::{Errand, Stage};
use shopper_domain::fact::Fact;
use shopper_domain::message::MessageId;
use shopper_domain::picks::{Ending, Pick};
use shopper_domain::search::{Search, Sought, Source, SourceState};
use shopper_domain::showing::Showing;
use shopper_domain::step::Trouble;
use shopper_domain::watch::Round;
use tracing::warn;

use crate::chat::{Chat, ChatError, Photo};
use crate::findings::Findings;
use crate::workers::work::{broker_trouble, chat_trouble};

// tells a person what their errand came to, in a message of its own
pub struct Answer<'a> {
    findings: Findings<'a>,
    chat: &'a dyn Chat,
}

impl<'a> Answer<'a> {
    pub fn new(broker: &'a dyn Broker, chat: &'a dyn Chat) -> Self {
        Self {
            findings: Findings::new(broker),
            chat,
        }
    }

    pub async fn run(&self, errand: &Errand, revision: u32, round: u32) -> Result<Fact, Trouble> {
        let Stage::Answering(answering, ending) = errand.stage() else {
            return Err(Trouble::Lasting {
                reason: "its errand has nothing to answer".to_owned(),
            });
        };
        // a round of its watch shows only what is new among the picks
        let shown = match (answering, ending) {
            (Round::News { .. }, Ending::Picked(picks)) => answering.newcomers(picks),
            (Round::First, Ending::Picked(picks)) => picks.picks().iter().collect(),
            (
                Round::First | Round::News { .. },
                Ending::Told | Ending::NothingFound | Ending::Unresearched | Ending::Failed,
            ) => Vec::new(),
        };
        let shown = shown.into_iter().map(Pick::candidate).collect::<Vec<CandidateNumber>>();

        // a want nobody took up is an order no place could read, or a place missing: the operator hears of it in
        // counts, without the person's words
        if let Round::First = answering {
            let is_things = |search: &&Search| match search.sought() {
                Sought::Things(_) => true,
                Sought::Report { .. } | Sought::Market(_) | Sought::Research => false,
            };
            let wants = errand.searches().iter().filter(is_things).collect::<Vec<_>>();
            let untaken = wants.iter().filter(|search| search.is_untaken()).collect::<Vec<_>>();
            let sources = untaken.iter().flat_map(|search| search.sources()).map(Source::state);
            let refused =
                sources.clone().filter(|state| matches!(state, SourceState::NotForThis { .. }));
            let silent = sources.filter(|state| **state == SourceState::Asked);

            if !untaken.is_empty() {
                let reason = format!(
                    "{} of its {} wants: {} times turned down and {} never answered",
                    untaken.len(),
                    wants.len(),
                    refused.count(),
                    silent.count()
                );
                warn!(errand = %errand.id(), reason, "nobody took up what an errand looks for");
            }
        }

        let candidates = shown.iter().filter_map(|number| errand.candidate(*number));
        let candidates = candidates.collect::<Vec<_>>();
        let photos = self.findings.photos(&candidates).await.map_err(broker_trouble)?;

        let message = match self.show(errand, answering, ending, &photos).await {
            // one photo Telegram won't take would keep the whole answer back
            Err(ChatError::Refused { reason, .. }) if !photos.is_empty() => {
                warn!(errand = %errand.id(), reason, "the picks go out without their photos");
                self.show(errand, answering, ending, &HashMap::new()).await
            }
            shown => shown,
        };
        let message = message.map_err(chat_trouble)?;

        Ok(Fact::Answered {
            revision,
            round,
            showing: Showing::new(message, errand.id(), shown),
        })
    }

    // the first answer whole, or what a round of its watch found
    async fn show(
        &self,
        errand: &Errand,
        answering: &Round,
        ending: &Ending,
        photos: &HashMap<CandidateNumber, Photo>,
    ) -> Result<MessageId, ChatError> {
        match (answering, ending) {
            (Round::News { .. }, Ending::Picked(picks)) => {
                self.chat.show_news(errand, answering, picks, photos).await
            }
            (
                Round::News { .. },
                Ending::Told | Ending::NothingFound | Ending::Unresearched | Ending::Failed,
            )
            | (Round::First, _) => self.chat.show_ending(errand, ending, photos).await,
        }
    }
}
