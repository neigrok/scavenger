use counterparty::placing::findings::{Finding, FindingFilter};
use counterparty::placing::port::{Broker, BrokerError, Window};
use futures_util::{StreamExt, TryStreamExt, stream};
use order_content::offer::OfferSheet;
use time::OffsetDateTime;

use crate::domain::batch::{Batch, Write};
use crate::domain::catalogue::Catalogue;
use crate::domain::item::ItemKey;
use crate::domain::numbers::OrderNumber;
use crate::domain::order::Order;
use crate::error::Error;
use crate::store::batches::CommitError;
use crate::store::database::Database;

// brings an order up to what the broker has of it: how far each source is, and what they found since the last time.
// Findings are only ever added at the end, so it goes on from as many as it has read
pub struct SyncOrder<'a> {
    broker: &'a dyn Broker,
    database: &'a Database,
}

impl<'a> SyncOrder<'a> {
    const PAGE: u64 = 100;
    const FILES_AT_ONCE: usize = 16;
    const LARGEST_SHEET: u64 = 1_000_000;

    pub fn new(broker: &'a dyn Broker, database: &'a Database) -> Self {
        Self { broker, database }
    }

    pub async fn run(&self, number: OrderNumber, now: OffsetDateTime) -> Result<Order, Error> {
        let orders = self.database.orders();
        let items = self.database.items();

        loop {
            let Some(order) = orders.find(number).await? else {
                return Err(Error::UnknownOrder(number));
            };
            if order.is_settled() {
                return Ok(order);
            }

            let mut batch = Batch::new();
            // the order is read before its findings: one that comes between the two is a finding more, never one missed
            let order = match self.broker.order(order.id()).await {
                Ok(read) => {
                    let window = Window::new(order.findings_read(), Self::PAGE);
                    let page =
                        self.broker.findings(&FindingFilter::by_order(order.id()), window).await?;
                    let posted = page.total();
                    let findings = self.with_sheets(page.into_items()).await?;

                    let order =
                        order.checked(&read, now).having_read(findings.len() as u64, posted);

                    let last_item = items.last_item().await?;
                    let last_telling = items.last_telling().await?;
                    let keys = findings
                        .iter()
                        .map(|(finding, _)| ItemKey::new(finding))
                        .collect::<Vec<_>>();
                    let known = items.by_keys(&keys).await?;
                    let catalogue = Catalogue::new(known, last_item, last_telling);
                    batch.merge(catalogue.receive(number, findings));

                    order
                }
                Err(error) if error.is_refused_as("not_found") => order.not_held(now),
                Err(error) => return Err(Error::Broker(error)),
            };
            batch.write(Write::ChangedOrder(order.clone()));

            match self.database.batches().commit(&batch).await {
                Ok(()) if order.findings_read() < order.findings_posted() && order.is_held() => {
                    continue;
                }
                Ok(()) => return Ok(order),
                Err(CommitError::Outdated) => continue,
                Err(CommitError::Store(error)) => return Err(Error::Store(error)),
            }
        }
    }

    async fn with_sheets(
        &self,
        findings: Vec<Finding>,
    ) -> Result<Vec<(Finding, OfferSheet)>, BrokerError> {
        stream::iter(findings)
            .map(async |finding| {
                let sheet = finding.files().iter().find(|file| {
                    file.role() == Some(OfferSheet::ROLE) && file.size() <= Self::LARGEST_SHEET
                });
                let Some(sheet) = sheet else {
                    return Ok((finding, OfferSheet::default()));
                };

                let download =
                    self.broker.file(finding.order_id(), finding.n(), sheet.name()).await?;
                let bytes = download.read_whole().await?;
                // a sheet that doesn't read says nothing, and what isn't said is shown as unknown
                let listed = serde_json::from_slice(&bytes).unwrap_or_default();

                Ok((finding, listed))
            })
            .buffered(Self::FILES_AT_ONCE)
            .try_collect()
            .await
    }
}
