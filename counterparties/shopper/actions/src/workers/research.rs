use counterparty::placing::port::Broker;
use shopper_domain::errand::{Errand, Stage};
use shopper_domain::fact::Fact;
use shopper_domain::step::Trouble;

use crate::findings::Findings;
use crate::models::{Dossier, Researcher, SegmentMarket};
use crate::repositories::MarketRepository;
use crate::workers::work::{broker_trouble, model_trouble, store_trouble};

// has a round of research read all that the rounds before it brought, what is said and what such things cost, and
// brings what it asks for next, or what it concluded
pub struct Research<'a> {
    findings: Findings<'a>,
    markets: &'a dyn MarketRepository,
    researcher: &'a dyn Researcher,
}

impl<'a> Research<'a> {
    pub fn new(
        broker: &'a dyn Broker,
        markets: &'a dyn MarketRepository,
        researcher: &'a dyn Researcher,
    ) -> Self {
        Self {
            findings: Findings::new(broker),
            markets,
            researcher,
        }
    }

    pub async fn run(&self, errand: &Errand, revision: u32, round: u32) -> Result<Fact, Trouble> {
        let Stage::Researching(_) = errand.stage() else {
            return Err(Trouble::Lasting {
                reason: "its errand isn't finding out what to look for".to_owned(),
            });
        };

        let segments = errand.segments().iter().map(|segment| segment.id()).collect::<Vec<_>>();
        let markets = self.markets.by_segments(&segments).await.map_err(store_trouble)?;
        let mut segment_markets = Vec::new();
        for market in &markets {
            let Some(text) = self.findings.market(market).await.map_err(broker_trouble)? else {
                continue;
            };

            segment_markets.push(SegmentMarket::new(
                errand.segment_names(market.segment()),
                text,
            ));
        }

        let dossier = Dossier::new(errand.goal(), round)
            .with_reports(errand.reports())
            .with_markets(segment_markets);
        let researched = self.researcher.research(&dossier).await.map_err(model_trouble)?;

        Ok(Fact::Researched {
            revision,
            round,
            researched,
        })
    }
}
