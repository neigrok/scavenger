use std::collections::HashMap;

use futures_util::{StreamExt, TryStreamExt, stream};
use seeker::findings::Finding;
use seeker::ids::OrderId;
use seeker::port::{Broker, BrokerError};
use shopper_domain::candidate::{Candidate, CandidateNumber, FindingPlace};

use crate::chat::Photo;

// what findings hold, read from the broker when it is needed: it keeps their files, and the shopper never does
pub struct Findings<'a> {
    broker: &'a dyn Broker,
}

impl<'a> Findings<'a> {
    // a text file past this is no listing, and Telegram takes no photo past ten megabytes
    const LARGEST_TEXT: u64 = 1_000_000;
    const LARGEST_PHOTO: u64 = 10_000_000;
    // how many candidates are read at once
    const AT_ONCE: usize = 8;

    pub fn new(broker: &'a dyn Broker) -> Self {
        Self { broker }
    }

    // each candidate's text as its finder delivered it, without its links, which say nothing to a reader; empty for
    // one the broker no longer has
    pub async fn texts(
        &self,
        candidates: &[&Candidate],
    ) -> Result<HashMap<CandidateNumber, String>, BrokerError> {
        let places = candidates.iter().map(|found| (found.number(), found.find().place()));

        stream::iter(places.collect::<Vec<_>>())
            .map(|(number, place)| async move {
                let text = self.text(place).await?;

                Ok((number, text))
            })
            .buffer_unordered(Self::AT_ONCE)
            .try_collect()
            .await
    }

    // the photo its finder put first, for each candidate that has one
    pub async fn photos(
        &self,
        candidates: &[&Candidate],
    ) -> Result<HashMap<CandidateNumber, Photo>, BrokerError> {
        let places = candidates.iter().map(|found| (found.number(), found.find().place()));

        let photos = stream::iter(places.collect::<Vec<_>>())
            .map(|(number, place)| async move {
                let photo = self.first_photo(place).await?;

                Ok::<_, BrokerError>(photo.map(|photo| (number, photo)))
            })
            .buffer_unordered(Self::AT_ONCE)
            .try_collect::<Vec<_>>()
            .await?;

        Ok(photos.into_iter().flatten().collect())
    }

    async fn text(&self, place: FindingPlace) -> Result<String, BrokerError> {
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

    async fn first_photo(&self, place: FindingPlace) -> Result<Option<Photo>, BrokerError> {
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
        match self.broker.slot(OrderId::new(place.order().uuid()), place.slot()).await {
            Ok(slot) => Ok(slot.value().finding()),
            Err(error) if error.is_refused_as("not_found") => Ok(None),
            Err(error) => Err(error),
        }
    }
}

// a record names each of its photos by its address, which is most of what some of them hold
fn without_links(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;

    while let Some(start) = rest.find("https://").or_else(|| rest.find("http://")) {
        let link = &rest[start..];
        let is_end = |character: char| {
            character.is_whitespace() || matches!(character, '"' | '\'' | '<' | '>' | ')' | '\\')
        };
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
                "Серый диван  900 AED",
            ]
        );
    }
}
