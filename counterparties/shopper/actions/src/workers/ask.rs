use std::collections::HashMap;

use counterparty::placing::counterparties::CounterpartyState;
use counterparty::placing::ids::OrderId as BrokerOrderId;
use counterparty::placing::orders::{Content, NewOrder};
use counterparty::placing::port::{Broker, Window};
use serde_json::{Map, Value, json};
use shopper_domain::errand::Errand;
use shopper_domain::fact::Fact;
use shopper_domain::goal::GoalError;
use shopper_domain::search::{CounterpartyId, OrderId, Sought};
use shopper_domain::step::Trouble;
use time::OffsetDateTime;

use crate::repositories::MarketRepository;
use crate::workers::work::{broker_trouble, store_trouble};

// publishes the order that looks for a want, asks for a report, for a segment's market or for research on what would do,
// and brings whom it was offered to; a market told lately is read as it is
pub struct Ask<'a> {
    broker: &'a dyn Broker,
    markets: &'a dyn MarketRepository,
}

impl<'a> Ask<'a> {
    pub fn new(broker: &'a dyn Broker, markets: &'a dyn MarketRepository) -> Self {
        Self { broker, markets }
    }

    pub async fn run(
        &self,
        errand: &Errand,
        order: OrderId,
        now: OffsetDateTime,
    ) -> Result<Fact, Trouble> {
        let lasting = |reason: String| Trouble::Lasting { reason };

        let search = errand.searches().iter().find(|search| search.order() == order);
        let Some(search) = search else {
            return Err(lasting(format!(
                "its errand knows no order {}",
                order.uuid()
            )));
        };

        let gone = |error: GoalError| lasting(format!("what it was for is gone: {error}"));
        let content = match search.sought() {
            Sought::Things(want) => {
                let want = errand.goal().find_want(*want).map_err(gone)?;

                want.terms().json().to_owned()
            }
            // docs/report-orders.md §1
            Sought::Report { inquiry, .. } => {
                let inquiry = errand.goal().find_inquiry(*inquiry).map_err(gone)?;

                json!({
                    "answer": "report",
                    "want": inquiry.about(),
                    "extra": { "questions": inquiry.questions() },
                })
                .to_string()
            }
            // docs/market-orders.md §1
            Sought::Market(segment) => {
                let markets = self.markets.by_segments(&[*segment]).await.map_err(store_trouble)?;
                if markets.iter().any(|market| market.is_fresh(now)) {
                    return Ok(Fact::MarketKnown(order));
                }

                let segments = errand.segments();
                let Some(named) = segments.iter().find(|named| named.id() == *segment) else {
                    return Err(lasting(
                        "what it was for is gone: no want names its segment".to_owned(),
                    ));
                };
                let mut content = serde_json::from_str::<Map<String, Value>>(named.json())
                    .map_err(|error| lasting(format!("its segment can't be read: {error}")))?;
                content.insert("answer".to_owned(), json!("market"));

                Value::Object(content).to_string()
            }
            // docs/research-orders.md §1
            Sought::Research => {
                let goal = errand.goal();
                let checks = goal
                    .checks()
                    .iter()
                    .map(|check| json!({ "what": check.what(), "weight": check.weight().name() }));

                json!({
                    "answer": "research",
                    "want": goal.title(),
                    "extra": {
                        "brief": goal.brief(),
                        "checks": checks.collect::<Vec<_>>(),
                        "notes": goal.notes(),
                    },
                })
                .to_string()
            }
        };
        let content = Content::typed(content)
            .map_err(|error| lasting(format!("its terms can't be sent: {error}")))?;

        // the same order however often it is sent, so asking twice is asking once
        let active_until = errand.open_until(search);
        let published = self
            .broker
            .publish(&NewOrder::new(
                BrokerOrderId::new(order.uuid()),
                active_until,
                content,
            ))
            .await
            .map_err(broker_trouble)?;

        let counterparties = self
            .broker
            .counterparties(Some(CounterpartyState::Registered), Window::new(0, 100))
            .await
            .map_err(broker_trouble)?;
        let titles = counterparties
            .items()
            .iter()
            .map(|counterparty| (counterparty.id().as_str(), counterparty.title()))
            .collect::<HashMap<_, _>>();
        let offered = published.offers().iter().map(|offer| {
            let counterparty = offer.counterparty().as_str();
            let title = titles.get(counterparty).copied().unwrap_or(counterparty);

            (CounterpartyId::new(counterparty), title.to_owned())
        });

        Ok(Fact::Asked {
            order,
            counterparties: offered.collect(),
        })
    }
}
