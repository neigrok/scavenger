use std::path::PathBuf;

use counterparty::placing::findings::{Finding, StoredFile};
use counterparty::placing::port::{Broker, BrokerError};
use serde_json::Value;

use crate::domain::item::Item;
use crate::domain::numbers::ItemNumber;
use crate::error::Error;
use crate::home::Home;
use crate::store::database::Database;

// what an item says in words, by whose words they are
#[derive(Clone, Debug, PartialEq)]
pub enum Words {
    // the seller's own, which are claims; none when the source shows none
    Seller(Option<String>),
    // what others say of a thing, each claim with who says it and where (docs/report-orders.md)
    Report(Value),
    // what such things are offered for, a line each (docs/market-orders.md)
    Market(String),
}

pub struct ShownItem {
    pub item: Item,
    pub words: Result<Words, BrokerError>,
    pub file_names: Vec<String>,
    pub saved: Vec<PathBuf>,
}

pub struct ShowItem<'a> {
    broker: &'a dyn Broker,
    database: &'a Database,
    home: &'a Home,
}

impl<'a> ShowItem<'a> {
    pub fn new(broker: &'a dyn Broker, database: &'a Database, home: &'a Home) -> Self {
        Self {
            broker,
            database,
            home,
        }
    }

    pub async fn run(&self, number: ItemNumber, saves_files: bool) -> Result<ShownItem, Error> {
        let Some(item) = self.database.items().find(number).await? else {
            return Err(Error::UnknownItem(number));
        };

        let told = item.latest();
        let finding = match self.broker.slot(told.order_id(), told.slot()).await {
            Ok(slot) => slot.value().finding(),
            // what is remembered is told all the same, unless files were asked for
            Err(error) if !saves_files => {
                return Ok(ShownItem {
                    item,
                    words: Err(error),
                    file_names: Vec::new(),
                    saved: Vec::new(),
                });
            }
            Err(error) => return Err(Error::Broker(error)),
        };
        let Some(finding) = finding else {
            unreachable!("an item is told from a finding, and a finding's slot stays ready");
        };

        let words = self.words(&finding).await;

        let mut saved = Vec::new();
        if saves_files {
            for file in finding.files() {
                let download =
                    self.broker.file(finding.order_id(), finding.n(), file.name()).await?;
                let bytes = download.read_whole().await?;

                saved.push(self.home.write_file(
                    &number.to_string(),
                    file.name().as_str(),
                    &bytes,
                )?);
            }
        }

        Ok(ShownItem {
            item,
            words,
            file_names: finding
                .files()
                .iter()
                .map(|file| file.name().as_str().to_owned())
                .collect(),
            saved,
        })
    }

    async fn words(&self, finding: &Finding) -> Result<Words, BrokerError> {
        let file = |role: &str| finding.files().iter().find(|file| file.role() == Some(role));

        if let Some(report) = file("report") {
            let text = self.text(finding, report).await?;
            let report = serde_json::from_str(&text).unwrap_or(Value::String(text));

            return Ok(Words::Report(report));
        }
        if let Some(market) = file("market") {
            return Ok(Words::Market(self.text(finding, market).await?));
        }
        if let Some(message) = file("message") {
            return Ok(Words::Seller(Some(self.text(finding, message).await?)));
        }

        let Some(record) = file("record") else {
            return Ok(Words::Seller(None));
        };
        let record = self.text(finding, record).await?;
        let record = serde_json::from_str::<Value>(&record).unwrap_or_default();

        // each source keeps the seller's words by a name of its own: CarSwitch's are among the car's details
        let words = ["/description", "/details/specialAboutCar"]
            .iter()
            .filter_map(|place| record.pointer(place)?.as_str())
            .map(str::trim)
            .find(|words| !words.is_empty());

        Ok(Words::Seller(words.map(str::to_owned)))
    }

    async fn text(&self, finding: &Finding, file: &StoredFile) -> Result<String, BrokerError> {
        let download = self.broker.file(finding.order_id(), finding.n(), file.name()).await?;
        let bytes = download.read_whole().await?;

        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
}
