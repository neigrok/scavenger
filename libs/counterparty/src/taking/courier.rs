use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, PoisonError};

use counterparty_domain::fingerprint::Fingerprint;
use counterparty_domain::market::Market;
use counterparty_domain::report::{Answered, Claim, Report};
use counterparty_domain::roll::Roll;
use serde::Serialize;
use time::OffsetDateTime;

use crate::taking::broker::{
    Broker, BrokerError, Envelope, File, OrderId, Repeated, ReservationId, SlotNumber,
};

// a photo of a thing found: its bytes, or none for one the broker has from before
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Photo {
    media_type: String,
    bytes: Option<Vec<u8>>,
    fingerprint: Option<Fingerprint>,
}

impl Photo {
    pub fn new(media_type: &str, bytes: Vec<u8>) -> Self {
        Self {
            media_type: media_type.to_owned(),
            bytes: Some(bytes),
            fingerprint: None,
        }
    }

    // a site gives a photo that changed another address, so the address is what the photo is known by
    pub fn with_url(self, url: &str) -> Self {
        Self {
            fingerprint: Some(Fingerprint::photo(url)),
            ..self
        }
    }
}

// which photos the broker has from before, so they needn't be fetched
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownPhotos {
    media_types: BTreeMap<Fingerprint, String>,
}

impl KnownPhotos {
    pub fn photo(&self, url: &str) -> Option<Photo> {
        let fingerprint = Fingerprint::photo(url);
        let media_type = self.media_types.get(&fingerprint)?;

        Some(Photo {
            media_type: media_type.clone(),
            bytes: None,
            fingerprint: Some(fingerprint),
        })
    }
}

// a thing found, as the owner gets it: what is said of it, and its files, each in its role
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parcel {
    envelope: Envelope,
    files: Vec<File>,
}

impl Parcel {
    pub fn new(envelope: Envelope) -> Self {
        Self {
            envelope,
            files: Vec::new(),
        }
    }

    pub fn with_file(mut self, file: File, role: &str) -> Self {
        self.envelope = self.envelope.with_role(file.name(), role);
        self.files.push(file);
        self
    }

    // photos are numbered from 1, in the order they are put in
    pub fn with_photo(mut self, photo: Photo) -> Self {
        let extension = match photo.media_type.as_str() {
            "image/png" => "png",
            "image/webp" => "webp",
            "image/avif" => "avif",
            _ => "jpg",
        };
        let photos = self.envelope.roles().values().filter(|role| *role == "photo").count();
        let name = format!("photo-{}.{extension}", photos + 1);

        self.envelope = self.envelope.with_role(&name, "photo");
        if let Some(fingerprint) = photo.fingerprint {
            self.envelope = self.envelope.with_file_fingerprint(&name, fingerprint);
        }
        if let Some(bytes) = photo.bytes {
            self.files.push(File::new(&name, &photo.media_type, bytes));
        }

        self
    }

    // what the thing is known by when it is found again. A parcel short of something goes without, so the thing is
    // fetched again
    pub fn with_fingerprint(self, fingerprint: Fingerprint) -> Self {
        Self {
            envelope: self.envelope.with_fingerprint(fingerprint),
            ..self
        }
    }

    // a market as its finding holds it: market.txt to read, and listings.jsonl to open a line by its number
    // (docs/market-orders.md §3)
    pub fn market(market: &Market) -> Self {
        let envelope = Envelope::new(market.looked_at(), &market.title());
        let envelope = match market.url() {
            Some(url) => envelope.with_url(url),
            None => envelope,
        };

        let listings = market
            .lines()
            .into_iter()
            .map(|(number, offer)| {
                let listed = Listed {
                    number,
                    price: Amount {
                        amount: offer.price().amount(),
                        currency: offer.price().currency(),
                    },
                    per: offer.price().period(),
                    url: offer.url(),
                    description: offer.description(),
                };

                // plain strings and numbers, which always serialize
                let listed = serde_json::to_string(&listed).unwrap_or_default();

                format!("{listed}\n")
            })
            .collect::<String>();

        let text = File::new("market.txt", "text/plain", market.text().into_bytes());
        let listings = File::new("listings.jsonl", "application/jsonl", listings.into_bytes());

        Parcel::new(envelope).with_file(text, "market").with_file(listings, "listings")
    }

    // a report as its finding holds it: report.json, each question in its order with what was found
    // (docs/report-orders.md §3)
    pub fn report(report: &Report, looked_at: OffsetDateTime) -> Self {
        let envelope = Envelope::new(looked_at, &format!("Report: {}", report.about()));

        // plain strings, which always serialize
        let written = serde_json::to_vec(&ReportOut::from(report)).unwrap_or_default();
        let file = File::new("report.json", "application/json", written);

        Parcel::new(envelope).with_file(file, "report")
    }

    // a roll as its finding holds it: roll.json, the ref of each thing listed (docs/rolls.md)
    pub fn roll(roll: &Roll, looked_at: OffsetDateTime) -> Self {
        let envelope = Envelope::new(looked_at, &roll.title());

        // plain strings, which always serialize
        let written = serde_json::to_vec(&RollOut::from(roll)).unwrap_or_default();
        let file = File::new("roll.json", "application/json", written);

        Parcel::new(envelope).with_file(file, "roll")
    }

    pub fn envelope(&self) -> &Envelope {
        &self.envelope
    }

    pub fn files(&self) -> &[File] {
        &self.files
    }
}

// a line of a market, as listings.jsonl holds it
#[derive(Serialize)]
struct Listed<'a> {
    number: usize,
    price: Amount<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    per: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<&'a str>,
    description: &'a str,
}

#[derive(Serialize)]
struct Amount<'a> {
    amount: String,
    currency: &'a str,
}

// report.json
#[derive(Serialize)]
struct ReportOut<'a> {
    about: &'a str,
    answers: Vec<AnsweredOut<'a>>,
}

#[derive(Serialize)]
struct AnsweredOut<'a> {
    question: &'a str,
    in_short: Option<&'a str>,
    claims: Vec<ClaimOut<'a>>,
}

#[derive(Serialize)]
struct ClaimOut<'a> {
    says: &'a str,
    who: &'a str,
    when: Option<&'a str>,
    url: &'a str,
}

impl<'a> From<&'a Report> for ReportOut<'a> {
    fn from(report: &'a Report) -> Self {
        Self {
            about: report.about(),
            answers: report.answers().iter().map(AnsweredOut::from).collect(),
        }
    }
}

impl<'a> From<&'a Answered> for AnsweredOut<'a> {
    fn from(answered: &'a Answered) -> Self {
        Self {
            question: answered.question(),
            in_short: answered.in_short(),
            claims: answered.claims().iter().map(ClaimOut::from).collect(),
        }
    }
}

impl<'a> From<&'a Claim> for ClaimOut<'a> {
    fn from(claim: &'a Claim) -> Self {
        Self {
            says: claim.says(),
            who: claim.who(),
            when: claim.when(),
            url: claim.url(),
        }
    }
}

// roll.json
#[derive(Serialize)]
struct RollOut<'a> {
    whole: bool,
    refs: &'a BTreeSet<String>,
}

impl<'a> From<&'a Roll> for RollOut<'a> {
    fn from(roll: &'a Roll) -> Self {
        Self {
            whole: roll.is_whole(),
            refs: roll.refs(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivered {
    Sent(SlotNumber),
    // the order already holds it
    Held,
}

// brings one order what is found for it, several things at once if need be, and each once however often it is found. A
// thing is known by its name at its place, with whatever makes it new again, such as its price
pub struct Courier<'a> {
    broker: &'a dyn Broker,
    order: OrderId,
    held: Mutex<BTreeSet<ReservationId>>,
}

impl<'a> Courier<'a> {
    // what the order holds already is asked of the broker, which remembers it when the counterparty doesn't
    pub async fn assigned(broker: &'a dyn Broker, order: OrderId) -> Result<Self, BrokerError> {
        let slots = broker.slots(order).await?;

        // a slot still open is a delivery that stopped halfway: it is finished, not held
        let held = slots
            .iter()
            .filter(|slot| slot.state().is_closed())
            .map(|slot| slot.reservation())
            .collect();

        Ok(Self {
            broker,
            order,
            held: Mutex::new(held),
        })
    }

    pub fn holds(&self, item: &str) -> bool {
        let held = self.held.lock().unwrap_or_else(PoisonError::into_inner);

        held.contains(&ReservationId::new(
            self.order,
            self.broker.counterparty(),
            item,
        ))
    }

    // an order has one roll: what its place listed as it was first read through
    pub async fn deliver_roll(
        &self,
        roll: &Roll,
        looked_at: OffsetDateTime,
    ) -> Result<Delivered, BrokerError> {
        self.deliver("roll", &Parcel::roll(roll, looked_at)).await
    }

    pub async fn known_photos(&self, urls: &[&str]) -> Result<KnownPhotos, BrokerError> {
        if urls.is_empty() {
            return Ok(KnownPhotos {
                media_types: BTreeMap::new(),
            });
        }

        let fingerprints = urls.iter().map(|url| Fingerprint::photo(url)).collect::<Vec<_>>();
        let media_types = self.broker.known(&fingerprints).await?;

        Ok(KnownPhotos { media_types })
    }

    // delivers a thing found as it was before, without fetching any of it; none when it wasn't found like this yet
    pub async fn repeat(
        &self,
        item: &str,
        fingerprint: &Fingerprint,
        observed_at: OffsetDateTime,
    ) -> Result<Option<Delivered>, BrokerError> {
        if self.holds(item) {
            return Ok(Some(Delivered::Held));
        }

        let reservation = ReservationId::new(self.order, self.broker.counterparty(), item);
        let repeated =
            self.broker.repeat(self.order, reservation, fingerprint, observed_at).await?;

        let delivered = match repeated {
            Repeated::Posted(slot) => Delivered::Sent(slot),
            Repeated::Closed => Delivered::Held,
            Repeated::Unknown => return Ok(None),
        };

        self.held.lock().unwrap_or_else(PoisonError::into_inner).insert(reservation);

        Ok(Some(delivered))
    }

    pub async fn deliver(&self, item: &str, parcel: &Parcel) -> Result<Delivered, BrokerError> {
        if self.holds(item) {
            return Ok(Delivered::Held);
        }

        let reservation = ReservationId::new(self.order, self.broker.counterparty(), item);
        let posted = async {
            let slot = self.broker.reserve(self.order, reservation).await?;

            for file in parcel.files() {
                self.broker.upload(self.order, slot, file).await?;
            }

            self.broker.ready(self.order, slot, parcel.envelope()).await?;

            Ok(slot)
        }
        .await;

        let delivered = match posted {
            Ok(slot) => Delivered::Sent(slot),
            // its slot was made ready before, and only the broker's answer was lost
            Err(BrokerError::SlotClosed { .. }) => Delivered::Held,
            Err(error) => return Err(error),
        };

        self.held.lock().unwrap_or_else(PoisonError::into_inner).insert(reservation);

        Ok(delivered)
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;
    use uuid::Uuid;

    use counterparty_domain::market::{Offer, Price};
    use counterparty_domain::report::{Grounds, Inquiry, Proposed};
    use serde_json::{Value, json};

    use super::*;
    use crate::taking::broker::{Slot, SlotState};
    use crate::taking::testing::FakeBroker;

    #[tokio::test]
    async fn a_thing_is_delivered_once_whatever_was_lost_or_left_halfway_on_the_way() {
        let order = OrderId::new(Uuid::from_u128(1));
        let broker = FakeBroker::new();
        let slot = |number, item, state| {
            (
                order,
                Slot::new(
                    SlotNumber::new(number),
                    ReservationId::new(order, "john-doe", item),
                    state,
                ),
            )
        };
        broker.slots.lock().await.extend([
            slot(1, "Big sofa", SlotState::Ready),
            slot(2, "Old lamp", SlotState::Open),
        ]);

        let envelope = Envelope::new(datetime!(2026-01-01 10:00 UTC), "Something");
        let parcel = Parcel::new(envelope.clone())
            .with_file(
                File::new("record.json", "application/json", b"{}".to_vec()),
                "record",
            )
            .with_photo(Photo::new("image/webp", b"front".to_vec()))
            .with_photo(Photo::new("image/jpeg", b"back".to_vec()));
        let courier = Courier::assigned(&broker, order).await.unwrap();

        let held_before = courier.deliver("Big sofa", &parcel).await.unwrap();
        let left_halfway = courier.deliver("Old lamp", &parcel).await.unwrap();

        // the chair is made ready, but the answer is lost: the next try finds it there
        *broker.loses_ready.lock().await = true;
        let lost = courier.deliver("Small chair", &parcel).await;
        let found_there = courier.deliver("Small chair", &parcel).await.unwrap();

        let uploads = broker.uploads.lock().await;
        let lamp_files = uploads
            .iter()
            .filter(|(_, slot, _)| *slot == SlotNumber::new(2))
            .map(|(_, _, file)| file.name())
            .collect::<Vec<_>>();

        assert_eq!(held_before, Delivered::Held);
        assert_eq!(left_halfway, Delivered::Sent(SlotNumber::new(2)));
        assert!(lost.is_err());
        assert_eq!(found_there, Delivered::Held);
        assert!(courier.holds("Small chair"));
        assert_eq!(lamp_files, ["record.json", "photo-1.webp", "photo-2.jpg"]);
        assert_eq!(
            broker.readies.lock().await[0],
            (
                order,
                SlotNumber::new(2),
                envelope
                    .with_role("record.json", "record")
                    .with_role("photo-1.webp", "photo")
                    .with_role("photo-2.jpg", "photo")
            )
        );
    }

    #[tokio::test]
    async fn a_thing_found_the_same_is_repeated_and_a_changed_one_brings_only_its_new_photos() {
        let broker = FakeBroker::new();
        let first_order = OrderId::new(Uuid::from_u128(1));
        let second_order = OrderId::new(Uuid::from_u128(2));
        let ten = datetime!(2026-01-01 10:00 UTC);
        let noon = datetime!(2026-01-01 12:00 UTC);
        let front = "https://example.com/front.webp";
        let back = "https://example.com/back.jpg";
        let sofa = Fingerprint::new("ad", &["Big sofa", "900"]);
        let cheaper_sofa = Fingerprint::new("ad", &["Big sofa", "800"]);

        let first = Courier::assigned(&broker, first_order).await.unwrap();
        let unknown = first.repeat("sofa:900", &sofa, ten).await.unwrap();
        let parcel = Parcel::new(Envelope::new(ten, "Big sofa, 900 AED"))
            .with_photo(Photo::new("image/webp", b"front".to_vec()).with_url(front))
            .with_fingerprint(sofa.clone());
        first.deliver("sofa:900", &parcel).await.unwrap();

        // the next order finds the sofa as it was, then cheaper and with one more photo
        let second = Courier::assigned(&broker, second_order).await.unwrap();
        let repeated = second.repeat("sofa:900", &sofa, noon).await.unwrap();
        let repeated_twice = second.repeat("sofa:900", &sofa, noon).await.unwrap();
        let changed = second.repeat("sofa:800", &cheaper_sofa, noon).await.unwrap();

        let known = second.known_photos(&[front, back]).await.unwrap();
        let parcel = Parcel::new(Envelope::new(noon, "Big sofa, 800 AED"))
            .with_photo(known.photo(front).unwrap())
            .with_photo(Photo::new("image/jpeg", b"back".to_vec()).with_url(back))
            .with_fingerprint(cheaper_sofa);
        second.deliver("sofa:800", &parcel).await.unwrap();

        let uploads = broker.uploads.lock().await;
        let uploads = uploads.iter().map(|(_, _, file)| file.name()).collect::<Vec<_>>();
        let readies = broker.readies.lock().await;
        assert_eq!((unknown, changed), (None, None));
        assert_eq!(repeated, Some(Delivered::Sent(SlotNumber::new(1))));
        assert_eq!(repeated_twice, Some(Delivered::Held));
        assert_eq!(known.photo(back), None);
        assert_eq!(uploads, ["photo-1.webp", "photo-2.jpg"]);
        assert_eq!(
            readies[1].2,
            Envelope::new(noon, "Big sofa, 900 AED")
                .with_role("photo-1.webp", "photo")
                .with_file_fingerprint("photo-1.webp", Fingerprint::photo(front))
                .with_fingerprint(sofa)
        );
        assert_eq!(
            readies[2].2.fingerprints().keys().collect::<Vec<_>>(),
            ["photo-1.webp", "photo-2.jpg"]
        );
    }

    #[test]
    fn a_market_is_one_parcel_with_its_text_and_a_listing_for_each_line() {
        let offers = vec![
            Offer::new(
                Price::whole(2000, "AED").per("month"),
                &["Corolla to rent"],
                "Corolla to rent\nYear: 2024",
            )
            .with_url("https://example.com/ad/1"),
            Offer::new(
                Price::whole(1800, "AED").per("month"),
                &["Old Corolla"],
                "Old Corolla",
            ),
        ];
        let market = Market::new(
            "\"corolla\" in Rental Cars",
            "Dubizzle",
            datetime!(2026-12-16 06:04 UTC),
            offers,
            0,
        );

        let parcel = Parcel::market(&market);
        let files = parcel
            .files()
            .iter()
            .map(|file| {
                (
                    file.name(),
                    file.media_type(),
                    String::from_utf8_lossy(file.bytes()).into_owned(),
                )
            })
            .collect::<Vec<_>>();

        assert_eq!(
            parcel.envelope(),
            &Envelope::new(
                datetime!(2026-12-16 06:04 UTC),
                "Market: \"corolla\" in Rental Cars, 2 listings"
            )
            .with_role("market.txt", "market")
            .with_role("listings.jsonl", "listings")
        );
        assert_eq!(
            files,
            [
                ("market.txt", "text/plain", market.text()),
                (
                    "listings.jsonl",
                    "application/jsonl",
                    "{\"number\":1,\"price\":{\"amount\":\"1800.00\",\"currency\":\"AED\"},\"per\":\"month\",\
                     \"description\":\"Old Corolla\"}\n\
                     {\"number\":2,\"price\":{\"amount\":\"2000.00\",\"currency\":\"AED\"},\"per\":\"month\",\
                     \"url\":\"https://example.com/ad/1\",\"description\":\"Corolla to rent\\nYear: 2024\"}\n"
                        .to_owned()
                ),
            ]
        );
    }

    struct Read;

    impl Grounds for Read {
        type Proposed = Claim;

        fn claim(&self, proposed: &Claim) -> Option<Claim> {
            Some(proposed.clone())
        }
    }

    #[test]
    fn a_report_is_one_parcel_with_each_question_and_what_was_found_for_it() {
        let questions = ["Was it recalled?", "What breaks?"].map(str::to_owned);
        let inquiry = Inquiry::new("Big stroller", &questions);
        let recall = Claim::new(
            "1,000 were recalled.",
            "A recall",
            Some("Jan 2026"),
            "https://example.com/recalls/1",
        );
        let report = Report::new(
            &inquiry,
            &[Proposed::new(1, "It was.", vec![recall])],
            &Read,
        );

        let parcel = Parcel::report(&report.unwrap(), datetime!(2026-12-16 06:04 UTC));
        let written = serde_json::from_slice::<Value>(parcel.files()[0].bytes()).unwrap();

        assert_eq!(
            parcel.envelope(),
            &Envelope::new(datetime!(2026-12-16 06:04 UTC), "Report: Big stroller")
                .with_role("report.json", "report")
        );
        assert_eq!(
            written,
            json!({
                "about": "Big stroller",
                "answers": [
                    {
                        "question": "Was it recalled?",
                        "in_short": "It was.",
                        "claims": [{
                            "says": "1,000 were recalled.",
                            "who": "A recall",
                            "when": "Jan 2026",
                            "url": "https://example.com/recalls/1",
                        }],
                    },
                    { "question": "What breaks?", "in_short": null, "claims": [] },
                ],
            })
        );
    }

    #[tokio::test]
    async fn an_order_is_told_one_roll_with_the_ref_of_each_thing_listed() {
        let order = OrderId::new(Uuid::from_u128(1));
        let broker = FakeBroker::new();
        let courier = Courier::assigned(&broker, order).await.unwrap();
        let looked_at = datetime!(2026-01-01 10:00 UTC);
        let roll = |refs: &[&str], is_whole| {
            Roll::new(
                refs.iter().map(|&named| named.to_owned()).collect(),
                is_whole,
            )
        };

        let first = courier.deliver_roll(&roll(&["sofa", "lamp"], false), looked_at).await.unwrap();
        let second = courier.deliver_roll(&roll(&["sofa"], true), looked_at).await.unwrap();

        let uploads = broker.uploads.lock().await;
        let written = uploads.iter().map(|(_, _, file)| String::from_utf8_lossy(file.bytes()));
        assert_eq!(first, Delivered::Sent(SlotNumber::new(1)));
        assert_eq!(second, Delivered::Held);
        assert_eq!(
            written.collect::<Vec<_>>(),
            [r#"{"whole":false,"refs":["lamp","sofa"]}"#]
        );
        assert_eq!(
            broker.readies.lock().await[0].2,
            Envelope::new(looked_at, "Roll: 2 listings, and there are more")
                .with_role("roll.json", "roll")
        );
    }
}
