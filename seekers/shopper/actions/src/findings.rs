use seeker::findings::{Finding, StoredFile};
use seeker::ids::OrderId;
use seeker::port::{Broker, BrokerError};
use shopper_domain::sighting::{FindingPlace, TextDigest};

use crate::chat::Photo;

// what findings hold, read from the broker when it is needed: it keeps their files, and the shopper never does
pub struct Findings<'a> {
    broker: &'a dyn Broker,
}

impl<'a> Findings<'a> {
    // a text file past this is no listing, and Telegram takes no photo past ten megabytes
    const LARGEST_TEXT: u64 = 1_000_000;
    const LARGEST_PHOTO: u64 = 10_000_000;

    pub fn new(broker: &'a dyn Broker) -> Self {
        Self { broker }
    }

    // the files that make an item's text
    pub fn text_files(finding: &Finding) -> Vec<&StoredFile> {
        let files = finding.files().iter();

        files.filter(|file| matches!(file.role(), Some("record" | "message" | "body"))).collect()
    }

    pub fn digest(finding: &Finding) -> TextDigest {
        let digests = Self::text_files(finding)
            .iter()
            .map(|file| file.sha256().to_owned())
            .collect::<Vec<_>>();

        TextDigest::new(&digests.join(" "))
    }

    // an item's text as its finder delivered it; none when the broker no longer has it
    pub async fn text(&self, place: FindingPlace) -> Result<Option<String>, BrokerError> {
        let Some(finding) = self.finding(place).await? else {
            return Ok(None);
        };

        let mut texts = Vec::new();
        for file in Self::text_files(&finding) {
            if file.size() > Self::LARGEST_TEXT {
                continue;
            }

            let download = self.broker.file(finding.order_id(), finding.n(), file.name()).await?;
            let bytes = download.read_whole().await?;
            texts.push(String::from_utf8_lossy(&bytes).into_owned());
        }

        Ok(Some(texts.join("\n\n")))
    }

    // the photo its finder put first
    pub async fn first_photo(&self, place: FindingPlace) -> Result<Option<Photo>, BrokerError> {
        let Some(finding) = self.finding(place).await? else {
            return Ok(None);
        };
        let photo = finding
            .files()
            .iter()
            .find(|file| file.is_image() && file.size() <= Self::LARGEST_PHOTO);
        let Some(photo) = photo else {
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
        match self.broker.slot(OrderId::new(place.order()), place.slot()).await {
            Ok(slot) => Ok(slot.value().finding()),
            Err(error) if error.is_refused_as("not_found") => Ok(None),
            Err(error) => Err(error),
        }
    }
}
