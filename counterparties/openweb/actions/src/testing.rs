use std::collections::BTreeSet;

use async_trait::async_trait;
use openweb_domain::inquiry::Inquiry;
use openweb_domain::report::{Claim, Proposed, Report};
use tokio::sync::Mutex;

use crate::researcher::{ResearchError, Researcher};

// finds that the thing was recalled, as the answer to the first question
#[derive(Default)]
pub struct FakeResearcher {
    pub researched: Mutex<u32>,
}

impl FakeResearcher {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl Researcher for FakeResearcher {
    async fn research(&self, inquiry: &Inquiry) -> Result<Report, ResearchError> {
        *self.researched.lock().await += 1;

        let page = "https://example.com/recalls/1";
        let recall = Claim::new("1,000 were recalled.", "A recall", Some("Jan 2026"), page);

        let recalled = Proposed::new(1, "It was.", vec![recall]);
        let report = Report::new(inquiry, &[recalled], &BTreeSet::from([page.to_owned()]))?;

        Ok(report)
    }
}
