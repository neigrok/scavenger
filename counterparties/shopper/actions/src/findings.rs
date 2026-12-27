use std::collections::BTreeSet;

use counterparty::placing::findings::Finding;
use counterparty::placing::ids::OrderId;
use counterparty::placing::port::{Broker, BrokerError};
use order_content::offer::{OfferSheet, OfferValue};
use serde::Deserialize;
use shopper_domain::buying::offer::{Currency, Money, Offer};
use shopper_domain::buying::value::{Number, Value, Variable};
use shopper_domain::listing::{FindingPlace, ItemId};
use shopper_domain::market::shelf::Roll;
use shopper_domain::report::{Answered, Claim, Report};
use shopper_domain::search::{self, CounterpartyId};
use tracing::warn;

use crate::chat::Photo;

#[derive(Deserialize)]
struct ReportIn {
    about: String,
    answers: Vec<AnsweredIn>,
}
#[derive(Deserialize)]
struct AnsweredIn {
    question: String,
    in_short: Option<String>,
    claims: Vec<ClaimIn>,
}
#[derive(Deserialize)]
struct ClaimIn {
    says: String,
    who: String,
    when: Option<String>,
    url: String,
}
impl ClaimIn {
    fn claim(&self) -> Option<Claim> {
        (self.url.starts_with("https://") || self.url.starts_with("http://"))
            .then(|| Claim::new(&self.says, &self.who, self.when.as_deref(), &self.url))
    }
}
impl From<ReportIn> for Report {
    fn from(report: ReportIn) -> Self {
        Report::new(
            &report.about,
            report
                .answers
                .into_iter()
                .map(|a| {
                    Answered::new(
                        &a.question,
                        a.in_short.as_deref(),
                        a.claims.iter().filter_map(ClaimIn::claim).collect(),
                    )
                })
                .collect(),
        )
    }
}

#[derive(Deserialize)]
struct RollIn {
    whole: bool,
    refs: Vec<String>,
}

#[derive(Clone, Copy)]
pub struct Findings<'a> {
    broker: &'a dyn Broker,
}

impl<'a> Findings<'a> {
    const LARGEST_TEXT: u64 = 1_000_000;
    const LARGEST_PHOTO: u64 = 10_000_000;
    const REPORT: &str = "report";
    const ROLL: &str = "roll";

    pub fn new(broker: &'a dyn Broker) -> Self {
        Self { broker }
    }
    pub fn is_report(finding: &Finding) -> bool {
        finding.files().iter().any(|f| f.role() == Some(Self::REPORT))
    }
    pub fn is_roll(finding: &Finding) -> bool {
        finding.files().iter().any(|file| file.role() == Some(Self::ROLL))
    }

    // what the finding's counterparty tells of it in typed values (docs/offers.md); nothing when it tells none
    pub async fn offer(&self, finding: &Finding) -> Result<Offer, BrokerError> {
        let sheet = finding
            .files()
            .iter()
            .find(|f| f.role() == Some(OfferSheet::ROLE) && f.size() <= Self::LARGEST_TEXT);
        let Some(sheet) = sheet else {
            return Ok(Offer::default());
        };

        let download = self.broker.file(finding.order_id(), finding.n(), sheet.name()).await?;
        let bytes = download.read_whole().await?;
        let sheet = match serde_json::from_slice::<OfferSheet>(&bytes) {
            Ok(sheet) => sheet,
            Err(error) => {
                warn!(order = %finding.order_id().uuid(), %error, "an offer doesn't read");
                return Ok(Offer::default());
            }
        };

        let price = sheet.price().and_then(|price| {
            let amount = price.amount().parse::<f64>().ok().filter(|amount| *amount > 0.0)?;

            Some(Money::new(
                Number::new(amount),
                Currency::new(price.currency()),
            ))
        });
        let attributes = sheet.attributes().iter().filter_map(|(name, value)| {
            let value = match value {
                OfferValue::Flag(flag) => Value::Flag(*flag),
                OfferValue::Number(number) => Value::number(number.as_f64()?),
                OfferValue::Text(text) => Value::text(text),
            };

            Some((Variable::new(name), value))
        });

        Ok(Offer::new(price, attributes.collect()))
    }

    pub async fn report(&self, finding: &Finding) -> Result<Option<Report>, BrokerError> {
        let Some(file) = finding
            .files()
            .iter()
            .find(|f| f.role() == Some(Self::REPORT) && f.size() <= Self::LARGEST_TEXT)
        else {
            return Ok(None);
        };
        let download = match self.broker.file(finding.order_id(), finding.n(), file.name()).await {
            Ok(d) => d,
            Err(e) if e.is_refused_as("not_found") => return Ok(None),
            Err(e) => return Err(e),
        };
        let bytes = download.read_whole().await?;
        match serde_json::from_slice::<ReportIn>(&bytes) {
            Ok(report) => Ok(Some(Report::from(report))),
            Err(error) => {
                warn!(order = %finding.order_id().uuid(), error = %error, "a report doesn't read");
                Ok(None)
            }
        }
    }

    // all its counterparty listed as it looked (docs/rolls.md), each thing known as a finding of it would be
    pub async fn roll(&self, finding: &Finding) -> Result<Option<Roll>, BrokerError> {
        let roll = finding
            .files()
            .iter()
            .find(|file| file.role() == Some(Self::ROLL) && file.size() <= Self::LARGEST_TEXT);
        let Some(roll) = roll else {
            return Ok(None);
        };

        let download = self.broker.file(finding.order_id(), finding.n(), roll.name()).await?;
        let bytes = download.read_whole().await?;
        let roll = match serde_json::from_slice::<RollIn>(&bytes) {
            Ok(roll) => roll,
            Err(error) => {
                warn!(order = %finding.order_id().uuid(), %error, "a roll doesn't read");
                return Ok(None);
            }
        };

        let counterparty = CounterpartyId::new(finding.holder().as_str());
        let place = FindingPlace::new(search::OrderId::new(finding.order_id().uuid()), finding.n());
        let items = roll
            .refs
            .iter()
            .map(|reference| ItemId::found(&counterparty, Some(reference.trim()), place))
            .collect::<BTreeSet<_>>();

        Ok(Some(Roll::new(
            items,
            roll.whole,
            finding.envelope().observed_at(),
        )))
    }

    pub async fn text(&self, place: FindingPlace) -> Result<String, BrokerError> {
        let Some(finding) = self.finding(place).await? else {
            return Ok(String::new());
        };
        let mut texts = Vec::new();
        for file in finding.files() {
            let is_text = matches!(file.role(), Some("record" | "message" | "body"));
            if !is_text || file.size() > Self::LARGEST_TEXT {
                continue;
            }
            let download = self.broker.file(finding.order_id(), finding.n(), file.name()).await?;
            let bytes = download.read_whole().await?;
            texts.push(without_links(&String::from_utf8_lossy(&bytes)));
        }
        Ok(texts.join("\n\n"))
    }

    pub async fn photo(&self, place: FindingPlace) -> Result<Option<Photo>, BrokerError> {
        self.first_photo(place).await
    }

    async fn first_photo(&self, place: FindingPlace) -> Result<Option<Photo>, BrokerError> {
        let Some(finding) = self.finding(place).await? else {
            return Ok(None);
        };
        let Some(photo) =
            finding.files().iter().find(|f| f.is_image() && f.size() <= Self::LARGEST_PHOTO)
        else {
            return Ok(None);
        };
        let download = self.broker.file(finding.order_id(), finding.n(), photo.name()).await?;
        let bytes = download.read_whole().await?;
        Ok(Some(Photo::new(
            photo.name().as_str(),
            photo.media_type(),
            bytes,
        )))
    }

    async fn finding(&self, place: FindingPlace) -> Result<Option<Finding>, BrokerError> {
        match self.broker.slot(OrderId::new(place.order().uuid()), place.slot()).await {
            Ok(slot) => Ok(slot.value().finding()),
            Err(e) if e.is_refused_as("not_found") => Ok(None),
            Err(e) => Err(e),
        }
    }
}

fn without_links(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("https://").or_else(|| rest.find("http://")) {
        let link = &rest[start..];
        let is_end =
            |c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | ')' | '\\');
        let length = link.find(is_end).unwrap_or(link.len());
        kept.push_str(&rest[..start]);
        rest = &link[length..];
    }
    kept.push_str(rest);
    kept.replace(r#","""#, "")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_text_loses_its_links_and_keeps_every_word_around_them() {
        let record = concat!(
            r#"{"name":"Grey sofa","photos":["https://shop.test/1.jpg","https://shop.test/2.jpg"],"#,
            r#""url":"http://shop.test/sofa","price":900}"#
        );
        let post = "Серый диван https://shop.test/sofa 900 AED";
        assert_eq!(
            [without_links(record), without_links(post)],
            [
                r#"{"name":"Grey sofa","photos":[""],"url":"","price":900}"#,
                "Серый диван  900 AED"
            ]
        );
    }
}
