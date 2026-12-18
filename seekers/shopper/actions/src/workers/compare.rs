use seeker::port::Broker;
use shopper_domain::candidate::Mark;
use shopper_domain::errand::{Errand, Stage};
use shopper_domain::fact::Fact;
use shopper_domain::market::Segment;
use shopper_domain::step::Trouble;

use crate::findings::Findings;
use crate::models::{Case, Comparer, SegmentMarket, Thing};
use crate::repositories::MarketRepository;
use crate::workers::work::{broker_trouble, model_trouble, store_trouble};

// has the few worth it read closely, each against the others, by what is said of such things and by what they are
// offered for, for the picks
pub struct Compare<'a> {
    findings: Findings<'a>,
    markets: &'a dyn MarketRepository,
    comparer: &'a dyn Comparer,
}

impl<'a> Compare<'a> {
    pub fn new(
        broker: &'a dyn Broker,
        markets: &'a dyn MarketRepository,
        comparer: &'a dyn Comparer,
    ) -> Self {
        Self {
            findings: Findings::new(broker),
            markets,
            comparer,
        }
    }

    pub async fn run(&self, errand: &Errand, revision: u32, round: u32) -> Result<Fact, Trouble> {
        let Stage::Comparing(comparing, shortlist) = errand.stage() else {
            return Err(Trouble::Lasting {
                reason: "its errand has nothing to compare".to_owned(),
            });
        };
        let kept = shortlist
            .kept()
            .iter()
            .filter_map(|number| errand.candidate(*number))
            .collect::<Vec<_>>();

        let mut texts = self.findings.texts(&kept).await.map_err(broker_trouble)?;
        let things = kept
            .into_iter()
            .map(|candidate| {
                let text = texts.remove(&candidate.number()).unwrap_or_default();
                Thing::new(candidate, errand.wants_met(candidate), text)
            })
            .collect();
        let turned_down = errand
            .candidates()
            .iter()
            .filter(|candidate| candidate.mark() == Some(Mark::Disliked))
            .collect();

        let segments =
            errand.goal().segments().iter().map(|segment| segment.id()).collect::<Vec<_>>();
        let markets = self.markets.by_segments(&segments).await.map_err(store_trouble)?;
        let mut segment_markets = Vec::new();
        for market in &markets {
            let Some(text) = self.findings.market(market).await.map_err(broker_trouble)? else {
                continue;
            };
            let wants = errand.goal().wants().iter();
            let wants =
                wants.filter(|want| want.segment().map(Segment::id) == Some(market.segment()));

            segment_markets.push(SegmentMarket::new(wants.collect(), text));
        }

        let case = Case::new(errand.goal(), things, turned_down)
            .with_reports(errand.reports())
            .with_markets(segment_markets)
            .with_news(comparing.news().to_vec());
        let picks = self.comparer.compare(&case).await.map_err(model_trouble)?;

        Ok(Fact::Compared {
            revision,
            round,
            picks,
        })
    }
}
