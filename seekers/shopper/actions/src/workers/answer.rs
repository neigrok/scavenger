use std::collections::HashMap;

use seeker::port::Broker;
use shopper_domain::candidate::CandidateNumber;
use shopper_domain::errand::{Errand, Stage};
use shopper_domain::fact::Fact;
use shopper_domain::picks::{Ending, Pick};
use shopper_domain::showing::Showing;
use shopper_domain::step::Trouble;
use tracing::warn;

use crate::chat::{Chat, ChatError};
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

    pub async fn run(&self, errand: &Errand, revision: u32) -> Result<Fact, Trouble> {
        let Stage::Answering(ending) = errand.stage() else {
            return Err(Trouble::Lasting {
                reason: "its errand has nothing to answer".to_owned(),
            });
        };
        let picked = match ending {
            Ending::Picked(picks) => picks.picks().iter().map(Pick::candidate).collect(),
            Ending::Told | Ending::NothingFound | Ending::Failed => Vec::<CandidateNumber>::new(),
        };

        let candidates = picked.iter().filter_map(|number| errand.candidate(*number));
        let candidates = candidates.collect::<Vec<_>>();
        let photos = self.findings.photos(&candidates).await.map_err(broker_trouble)?;

        let message = match self.chat.show_ending(errand, ending, &photos).await {
            // one photo Telegram won't take would keep the whole answer back
            Err(ChatError::Refused { reason, .. }) if !photos.is_empty() => {
                warn!(errand = %errand.id(), reason, "the picks go out without their photos");
                self.chat.show_ending(errand, ending, &HashMap::new()).await
            }
            shown => shown,
        };
        let message = message.map_err(chat_trouble)?;

        Ok(Fact::Answered {
            revision,
            showing: Showing::new(errand.person(), message, errand.id(), picked),
        })
    }
}
