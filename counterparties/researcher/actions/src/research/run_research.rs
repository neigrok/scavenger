use async_trait::async_trait;
use counterparty::placing::ids::OrderId as PlacedId;
use counterparty::placing::orders::{Content, NewOrder, OrderFilter};
use counterparty::placing::port::{Broker, Window};
use counterparty::taking::broker::{Envelope, File};
use counterparty::taking::courier::{Courier, Parcel};
use counterparty::taking::look::{Again, Look, LookError};
use counterparty::taking::open_orders::OpenOrder;
use researcher_domain::brief::Brief;
use researcher_domain::conclusion::Researched;
use researcher_domain::dossier::Dossier;
use researcher_domain::lookups::OrderId;
use researcher_domain::rounds::{Asked, Next, Rounds};
use tracing::info;

use crate::clock::Clock;
use crate::findings::Findings;
use crate::researcher::Researcher;
use crate::wire::{MarketOrderOut, ReportOrderOut, ResearchOut, asked_lookups};

// what a research order's one finding is reserved as, so a researcher that restarts never posts a second
const RESEARCH: &str = "research";
// the most orders research places for one order, all its rounds together
const MOST_PLACED: u64 = 100;

// runs a research order's rounds: each reads all that came of the orders the rounds before it placed, and asks for more
// in orders of its own that serve the research, or concludes and delivers research.json (docs/research-orders.md)
pub struct RunResearch<'a> {
    broker: &'a dyn Broker,
    researcher: &'a dyn Researcher,
    clock: &'a dyn Clock,
}

impl<'a> RunResearch<'a> {
    pub fn new(
        broker: &'a dyn Broker,
        researcher: &'a dyn Researcher,
        clock: &'a dyn Clock,
    ) -> Self {
        Self {
            broker,
            researcher,
            clock,
        }
    }
}

#[async_trait]
impl Look<Brief, Rounds> for RunResearch<'_> {
    async fn look(
        &self,
        order: &OpenOrder<Brief>,
        rounds: &mut Rounds,
        courier: &Courier<'_>,
    ) -> Result<Again, LookError> {
        if courier.holds(RESEARCH) {
            return Ok(Again::Never);
        }

        // what the rounds so far asked for, and how far it is in
        let research = OrderId::new(order.id().value());
        let served = PlacedId::new(research.uuid());
        let me = self.broker.connection().client().clone();
        let filter = OrderFilter::serving(me, served);
        let placed = self.broker.orders(&filter, Window::new(0, MOST_PLACED)).await?;
        let mut asked = Vec::new();
        for placed in placed.items() {
            let read = self.broker.order(placed.id()).await?;
            asked.push(Asked::new(placed.published_at(), read.is_in()));
        }

        let now = self.clock.now();
        let active_until = order.order().active_until();
        let round = match rounds.next(&asked, now, active_until) {
            Next::Wait(until) => return Ok(Again::Underway((until - now).unsigned_abs())),
            Next::Round(round) => round,
        };

        let placed_ids = placed.items().iter().map(|placed| placed.id()).collect::<Vec<_>>();
        let found = Findings::new(self.broker).found(&placed_ids).await?;
        let contents = placed.items().iter().map(|placed| placed.content().text());
        let asked_for = asked_lookups(&contents.collect::<Vec<_>>());
        let dossier = Dossier::new(order.query(), round, asked_for, found);
        let researched = self.researcher.research(&dossier).await?;

        let conclusion = match researched {
            Researched::Concluded(conclusion) => conclusion,
            Researched::More(lookups) => {
                // what was asked before is read from its order still; asked again, it would be refused for lasting longer
                let placed_ids = placed_ids.iter().map(|placed| OrderId::new(placed.uuid()));
                let lookups = lookups.unasked(research, &placed_ids.collect::<Vec<_>>());
                let unwritable = |error: serde_json::Error| {
                    LookError::new(&format!(
                        "an order research asks for can't be written: {error}"
                    ))
                };

                let reports = lookups.inquiries().iter().map(|inquiry| {
                    let content = serde_json::to_string(&ReportOrderOut::from(inquiry))?;
                    Ok((inquiry.order(research), content))
                });
                let markets = lookups.markets().iter().map(|market| {
                    let content = serde_json::to_string(&MarketOrderOut::new(market)?)?;
                    Ok((market.order(research), content))
                });
                let orders = reports.chain(markets).collect::<Result<Vec<_>, serde_json::Error>>();
                let orders = orders.map_err(unwritable)?;

                // the round is taken as soon as it is answered: a round that couldn't place all it asked for is read
                // by the next with what it did place, and one that asks for nothing new is ready to conclude
                *rounds = match lookups.is_empty() {
                    true => rounds.ready(),
                    false => rounds.asked(),
                };
                for (id, content) in orders {
                    let content = Content::typed(content)
                        .map_err(|error| LookError::new(&error.to_string()))?;
                    let serving = NewOrder::new(PlacedId::new(id.uuid()), active_until, content);
                    self.broker.publish(&serving.serving(served)).await?;
                }

                info!(
                    order = %research,
                    round = round.number(),
                    inquiries = lookups.inquiries().len(),
                    markets = lookups.markets().len(),
                    "research asked for more"
                );

                return Ok(Again::Underway(std::time::Duration::ZERO));
            }
        };

        let research_out = ResearchOut::new(order.query(), &conclusion);
        let written = research_out.and_then(|research_out| serde_json::to_vec(&research_out));
        let written = written
            .map_err(|error| LookError::new(&format!("the research can't be written: {error}")))?;
        let envelope = Envelope::new(now, &format!("Research: {}", order.query().want()));
        let parcel = Parcel::new(envelope).with_file(
            File::new("research.json", "application/json", written),
            RESEARCH,
        );

        courier.deliver(RESEARCH, &parcel).await?;

        info!(
            order = %research,
            rounds = round.number(),
            wants = conclusion.wants().len(),
            "research concluded"
        );

        Ok(Again::Never)
    }
}

#[cfg(test)]
mod tests {
    use counterparty::placing::counterparties::{Counterparty, CounterpartyState};
    use counterparty::placing::ids::ClientId;
    use counterparty::placing::orders::{Answer, Answered};
    use counterparty::placing::port::Connection;
    use counterparty::placing::testing::{FakeBroker as FakePlacing, FakeFinding};
    use counterparty::taking::testing::{FakeBroker, order};
    use researcher_domain::brief::{Need, Weight};
    use researcher_domain::conclusion::{Conclusion, GuideLine, Judged, Meets, Want};
    use researcher_domain::dossier::{Answered as ReportAnswered, Claim, MarketText, Report};
    use researcher_domain::lookups::{Inquiry, Lookups, Market};
    use serde_json::{Value, json};
    use time::macros::datetime;

    use super::*;
    use crate::testing::{FakeResearcher, FixedClock};

    #[tokio::test]
    async fn research_asks_for_more_in_orders_serving_its_own_and_concludes_with_all_that_came_of_them()
     {
        let web = Counterparty::new(
            ClientId::new("web".to_owned()),
            "The web".to_owned(),
            None,
            datetime!(2026-01-01 9:00 UTC),
            CounterpartyState::Registered,
        );
        let looking = Answered::new(Answer::Yes, None, datetime!(2026-01-01 10:00 UTC));
        let researcher = ClientId::new("researcher".to_owned());
        let connection =
            Connection::new("http://broker.test/".parse().unwrap(), researcher.clone());
        let placing = FakePlacing::new(connection, vec![(web, Some(looking))]);
        let taking = FakeBroker::new();

        let recalls = Inquiry::new("Big sofa", &["Was it recalled?".to_owned()]);
        let sofas = Market::new("Big sofas", r#"{"want":"big sofa"}"#);
        let recall_list = Claim::new(
            "It was never recalled.",
            "A recall list",
            None,
            "https://example.com/recalls",
        );
        let sharp = Need::new("No sharp edges", Weight::Safety, "a toddler at home");
        let big_sofa = Want::new(
            "Big sofa",
            r#"{"want":"big sofa","budget":{"amount":"2000","currency":"AED"}}"#,
            Some(r#"{"want":"big sofa"}"#),
        )
        .with_judged(vec![Judged::new(
            &sharp,
            Meets::Yes,
            "round arms",
            Some(recall_list.clone()),
        )]);
        let conclusion = Conclusion::new(
            vec![GuideLine::new(
                "Nobody recalled it",
                vec![recall_list.clone()],
            )],
            vec![big_sofa],
            vec![sharp],
            "They have a big dog",
        );
        let model = FakeResearcher::new(vec![
            Researched::More(Lookups::new(vec![recalls.clone()], vec![sofas])),
            Researched::Concluded(conclusion),
        ]);
        let clock = FixedClock::new(datetime!(2026-01-01 10:00 UTC));
        let look = RunResearch::new(&placing, &model, &clock);

        let content = r#"{"answer":"research","want":"A big sofa","extra":{"brief":"A family with a big dog"}}"#;
        let brief = Brief::new("A big sofa", "A family with a big dog", Vec::new(), "");
        let research = OpenOrder::new(order(1, content), brief);
        let served = OrderId::new(research.id().value());
        let mut rounds = Rounds::new();
        let courier = Courier::assigned(&taking, research.id()).await.unwrap();

        let asking = look.look(&research, &mut rounds, &courier).await.unwrap();

        let report_order = PlacedId::new(recalls.order(served).uuid());
        let report = json!({
            "about": "Big sofa",
            "answers": [{
                "question": "Was it recalled?",
                "in_short": "No.",
                "claims": [
                    {"says": "It was never recalled.", "who": "A recall list", "when": null, "url": "https://example.com/recalls"},
                    {"says": "Ours broke.", "who": "An owner", "when": null, "url": "not a page"}
                ]
            }]
        });
        let reported = FakeFinding::new("web", report_order, 1, "Report: Big sofa").with_file(
            "report.json",
            "report",
            &report.to_string(),
        );
        placing.post(&reported).await;
        let market_order =
            PlacedId::new(Market::new("", r#"{"want":"big sofa"}"#).order(served).uuid());
        let market = FakeFinding::new("web", market_order, 1, "Big sofas, on Big shop").with_file(
            "market.txt",
            "market",
            "AED 500 · 1 · Old sofa",
        );
        placing.post(&market).await;

        clock.set(datetime!(2026-01-01 10:01 UTC));
        let waiting = look.look(&research, &mut rounds, &courier).await.unwrap();
        clock.set(datetime!(2026-01-01 10:03 UTC));
        let concluding = look.look(&research, &mut rounds, &courier).await.unwrap();
        let done = look.look(&research, &mut rounds, &courier).await.unwrap();

        let agains = [asking, waiting, concluding, done].map(|again| match again {
            Again::After(after) => format!("after {}s", after.as_secs()),
            Again::Underway(after) => format!("underway, after {}s", after.as_secs()),
            Again::OnNews(_) => "on news".to_owned(),
            Again::Never => "never".to_owned(),
        });
        assert_eq!(
            agains,
            [
                "underway, after 0s",
                "underway, after 20s",
                "never",
                "never"
            ]
        );

        let filter = OrderFilter::serving(researcher, PlacedId::new(served.uuid()));
        let placed = placing.orders(&filter, Window::new(0, 10)).await.unwrap();
        let placed = placed.items().iter().map(|placed| {
            let serves = placed.serves().map(PlacedId::uuid);
            (
                placed.content().text().to_owned(),
                serves,
                placed.active_until(),
            )
        });
        let until = research.order().active_until();
        assert_eq!(
            placed.collect::<Vec<_>>(),
            [
                (
                    r#"{"answer":"report","want":"Big sofa","extra":{"questions":["Was it recalled?"]}}"#.to_owned(),
                    Some(served.uuid()),
                    until
                ),
                (
                    r#"{"answer":"market","want":"big sofa"}"#.to_owned(),
                    Some(served.uuid()),
                    until
                ),
            ]
        );

        let dossiers = model.dossiers.lock().await;
        let rounds = dossiers.iter().map(|dossier| dossier.round().number());
        assert_eq!(rounds.collect::<Vec<_>>(), [1, 2]);
        let asked = Lookups::new(
            vec![recalls],
            vec![Market::new("big sofa", r#"{"want":"big sofa"}"#)],
        );
        assert_eq!(dossiers[1].asked(), &asked);
        let answered = ReportAnswered::new("Was it recalled?", Some("No."), vec![recall_list]);
        assert_eq!(
            dossiers[1].reports(),
            [&Report::new("Big sofa", vec![answered])]
        );
        assert_eq!(
            dossiers[1].markets(),
            [&MarketText::new("AED 500 · 1 · Old sofa")]
        );

        let uploads = taking.uploads.lock().await;
        let delivered = serde_json::from_slice::<Value>(uploads[0].2.bytes()).unwrap();
        assert_eq!(uploads.len(), 1);
        assert_eq!(
            delivered,
            json!({
                "about": "A big sofa",
                "guide": [{
                    "says": "Nobody recalled it",
                    "claims": [{"says": "It was never recalled.", "who": "A recall list", "when": null, "url": "https://example.com/recalls"}]
                }],
                "wants": [{
                    "name": "Big sofa",
                    "terms": {"want": "big sofa", "budget": {"amount": "2000", "currency": "AED"}},
                    "segment": {"want": "big sofa"},
                    "judged": [{
                        "need": "No sharp edges",
                        "meets": "yes",
                        "why": "round arms",
                        "claim": {"says": "It was never recalled.", "who": "A recall list", "when": null, "url": "https://example.com/recalls"}
                    }]
                }],
                "needs": [{"what": "No sharp edges", "weight": "safety", "why": "a toddler at home"}],
                "notes": "They have a big dog"
            })
        );
    }
}
