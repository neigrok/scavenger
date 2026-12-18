use counterparty::placing::findings::{Finding, FindingFilter};
use counterparty::placing::ids::OrderId;
use counterparty::placing::port::{Broker, BrokerError, Window};
use researcher_domain::dossier::{Found, MarketText, Report};
use tracing::warn;

use crate::wire::ReportIn;

// what came of the orders research placed, read from the broker each round: it keeps their files, and research never does
pub struct Findings<'a> {
    broker: &'a dyn Broker,
}

impl<'a> Findings<'a> {
    // a text file past this is no report and no market
    const LARGEST_TEXT: u64 = 1_000_000;
    // the role of a report's file, and of a market's text (docs/report-orders.md §3, docs/market-orders.md §3.1)
    const REPORT: &str = "report";
    const MARKET: &str = "market";
    // the most findings an order of research has: a report, or a market from each counterparty that tells one
    const MOST: u64 = 100;

    pub fn new(broker: &'a dyn Broker) -> Self {
        Self { broker }
    }

    // each report and each market these orders brought, in their order; one the broker no longer has, or one that doesn't
    // read, is passed over
    pub async fn found(&self, orders: &[OrderId]) -> Result<Vec<Found>, BrokerError> {
        let mut found = Vec::new();

        for order in orders {
            let filter = FindingFilter::by_order(*order);
            let findings = self.broker.findings(&filter, Window::new(0, Self::MOST)).await?;

            for finding in findings.items() {
                if let Some(bytes) = self.file(finding, Self::REPORT).await? {
                    match serde_json::from_slice::<ReportIn>(&bytes) {
                        Ok(report) => found.push(Found::Report(Report::from(report))),
                        Err(error) => {
                            let counterparty = finding.holder().as_str();
                            warn!(order = %order.uuid(), counterparty, %error, "a report doesn't read");
                        }
                    }
                    continue;
                }

                if let Some(bytes) = self.file(finding, Self::MARKET).await? {
                    let text = String::from_utf8_lossy(&bytes);
                    found.push(Found::Market(MarketText::new(&text)));
                }
            }
        }

        Ok(found)
    }

    // the file of a finding that has this role, whole, unless it is too long to be text or the broker no longer has it
    async fn file(&self, finding: &Finding, role: &str) -> Result<Option<Vec<u8>>, BrokerError> {
        let file = finding
            .files()
            .iter()
            .find(|file| file.role() == Some(role) && file.size() <= Self::LARGEST_TEXT);
        let Some(file) = file else {
            return Ok(None);
        };

        let download = match self.broker.file(finding.order_id(), finding.n(), file.name()).await {
            Ok(download) => download,
            Err(error) if error.is_refused_as("not_found") => return Ok(None),
            Err(error) => return Err(error),
        };

        Ok(Some(download.read_whole().await?))
    }
}
