use std::collections::HashMap;

use counterparty::placing::findings::Finding;
use counterparty::placing::ids::OrderId;
use counterparty::placing::port::{Broker, BrokerError};
use futures_util::{StreamExt, TryStreamExt, stream};
use order_content::terms::{ContentError, SegmentIn, TermsIn};
use serde::Deserialize;
use shopper_domain::candidate::{Candidate, CandidateNumber, FindingPlace};
use shopper_domain::goal::{NewWant, Terms};
use shopper_domain::market::{Market, MarketText, Segment};
use shopper_domain::needs::{Judged, Meets, Need, Weight};
use shopper_domain::report::{Answered, Claim, Report};
use shopper_domain::research::{Assessment, Conclusion, GuideLine};
use tracing::warn;

use crate::chat::Photo;

// the file of a report (docs/report-orders.md §3)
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
    // what can't be looked at where it was said is no claim
    fn claim(&self) -> Option<Claim> {
        let is_page = self.url.starts_with("https://") || self.url.starts_with("http://");

        is_page.then(|| Claim::new(&self.says, &self.who, self.when.as_deref(), &self.url))
    }
}

impl From<ReportIn> for Report {
    fn from(report: ReportIn) -> Self {
        let answers = report.answers.iter().map(|answered| {
            let claims = answered.claims.iter().filter_map(ClaimIn::claim);

            Answered::new(
                &answered.question,
                answered.in_short.as_deref(),
                claims.collect(),
            )
        });

        Report::new(&report.about, answers.collect())
    }
}

// research.json (docs/research-orders.md §3)
#[derive(Deserialize)]
struct ResearchIn {
    guide: Vec<GuideLineIn>,
    wants: Vec<WantIn>,
    needs: Vec<NeedIn>,
    notes: String,
}

#[derive(Deserialize)]
struct GuideLineIn {
    says: String,
    claims: Vec<ClaimIn>,
}

#[derive(Deserialize)]
struct WantIn {
    name: String,
    terms: TermsIn,
    segment: Option<SegmentIn>,
    #[serde(default)]
    judged: Vec<JudgedIn>,
}

#[derive(Deserialize)]
struct NeedIn {
    what: String,
    weight: WeightIn,
    #[serde(default)]
    why: String,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum WeightIn {
    Safety,
    Must,
    Nice,
}

#[derive(Deserialize)]
struct JudgedIn {
    // the need's `what`
    need: String,
    meets: MeetsIn,
    why: String,
    claim: Option<ClaimIn>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum MeetsIn {
    Yes,
    Partly,
    No,
    Unknown,
}

impl ResearchIn {
    // the terms and segments are written again as the shopper writes them, so the same segment is the same market
    fn conclusion(&self) -> Result<Conclusion, ContentError> {
        let guide = self.guide.iter().map(|line| {
            let claims = line.claims.iter().filter_map(ClaimIn::claim);

            GuideLine::new(&line.says, claims.collect())
        });
        let wants = self.wants.iter().map(|want| {
            let terms = Terms::new(&want.terms.json()?);
            let segment = want.segment.as_ref().map(SegmentIn::json).transpose()?;

            Ok(NewWant::new(want.name.trim(), terms)
                .with_segment(segment.as_deref().map(Segment::new)))
        });
        let needs = self.needs.iter().map(|need| {
            let weight = match need.weight {
                WeightIn::Safety => Weight::Safety,
                WeightIn::Must => Weight::Must,
                WeightIn::Nice => Weight::Nice,
            };

            Need::new(&need.what, weight, &need.why)
        });
        let needs = needs.collect::<Vec<_>>();

        // a verdict on a need it doesn't name is on nothing
        let assessments = self.wants.iter().map(|want| {
            let judged = want.judged.iter().filter_map(|judged| {
                let need = needs.iter().find(|need| need.what() == judged.need.trim())?;
                let meets = match judged.meets {
                    MeetsIn::Yes => Meets::Yes,
                    MeetsIn::Partly => Meets::Partly,
                    MeetsIn::No => Meets::No,
                    MeetsIn::Unknown => Meets::Unknown,
                };
                let source = judged.claim.as_ref().and_then(ClaimIn::claim);

                Some(Judged::new(need, meets, &judged.why).with_source(source))
            });

            Assessment::new(want.name.trim(), judged.collect())
        });
        let assessments = assessments.filter(|assessment| !assessment.judged().is_empty());

        Ok(Conclusion::new(
            guide.collect(),
            wants.collect::<Result<_, ContentError>>()?,
            assessments.collect(),
            needs,
            self.notes.trim(),
        ))
    }
}

// a market's listing as its counterparty keeps it in full (docs/market-orders.md §3.2)
#[derive(Deserialize)]
struct ListedIn {
    number: u32,
    price: AmountIn,
    per: Option<String>,
    url: Option<String>,
    description: String,
}

#[derive(Deserialize)]
struct AmountIn {
    amount: String,
    currency: String,
}

// what findings hold, read from the broker when it is needed: it keeps their files, and the shopper never does
#[derive(Clone, Copy)]
pub struct Findings<'a> {
    broker: &'a dyn Broker,
}

impl<'a> Findings<'a> {
    // a text file past this is no listing, and Telegram takes no photo past ten megabytes
    const LARGEST_TEXT: u64 = 1_000_000;
    const LARGEST_PHOTO: u64 = 10_000_000;
    // the roles of a report's file, of research's, and of a market's two
    const REPORT: &str = "report";
    const RESEARCH: &str = "research";
    const MARKET: &str = "market";
    const LISTINGS: &str = "listings";
    // how many candidates are read at once
    const AT_ONCE: usize = 8;

    pub fn new(broker: &'a dyn Broker) -> Self {
        Self { broker }
    }

    pub fn is_report(finding: &Finding) -> bool {
        finding.files().iter().any(|file| file.role() == Some(Self::REPORT))
    }

    pub fn is_research(finding: &Finding) -> bool {
        finding.files().iter().any(|file| file.role() == Some(Self::RESEARCH))
    }

    pub fn is_market(finding: &Finding) -> bool {
        finding.files().iter().any(|file| file.role() == Some(Self::MARKET))
    }

    // a market as its counterparty wrote it, if the broker still has it
    pub async fn market(&self, market: &Market) -> Result<Option<MarketText>, BrokerError> {
        let Some(bytes) = self.file(market.place(), Self::MARKET).await? else {
            return Ok(None);
        };

        Ok(Some(MarketText::new(&String::from_utf8_lossy(&bytes))))
    }

    // one of a market's listings by its number there, with its price, its address and all its counterparty has of it
    pub async fn listing(
        &self,
        market: &Market,
        number: u32,
    ) -> Result<Option<String>, BrokerError> {
        let Some(bytes) = self.file(market.place(), Self::LISTINGS).await? else {
            return Ok(None);
        };

        let text = String::from_utf8_lossy(&bytes);
        let mut listings =
            text.lines().filter_map(|line| serde_json::from_str::<ListedIn>(line).ok());
        let Some(listed) = listings.find(|listed| listed.number == number) else {
            return Ok(None);
        };

        let per = listed.per.map(|per| format!(" a {per}")).unwrap_or_default();
        let url = listed.url.map(|url| format!("\n{url}")).unwrap_or_default();

        Ok(Some(format!(
            "{} {}{per}{url}\n\n{}",
            listed.price.currency, listed.price.amount, listed.description
        )))
    }

    // the report a finding is, if it is one that reads
    pub async fn report(&self, finding: &Finding) -> Result<Option<Report>, BrokerError> {
        let file = finding
            .files()
            .iter()
            .find(|file| file.role() == Some(Self::REPORT) && file.size() <= Self::LARGEST_TEXT);
        let Some(file) = file else {
            return Ok(None);
        };

        let download = match self.broker.file(finding.order_id(), finding.n(), file.name()).await {
            Ok(download) => download,
            Err(error) if error.is_refused_as("not_found") => return Ok(None),
            Err(error) => return Err(error),
        };
        let bytes = download.read_whole().await?;

        match serde_json::from_slice::<ReportIn>(&bytes) {
            Ok(report) => Ok(Some(Report::from(report))),
            Err(error) => {
                let counterparty = finding.holder().as_str();
                warn!(order = %finding.order_id().uuid(), counterparty, %error, "a report doesn't read");

                Ok(None)
            }
        }
    }

    // what the research a finding is concluded, if it reads: research that concludes with nothing to look for didn't
    pub async fn research(&self, finding: &Finding) -> Result<Option<Conclusion>, BrokerError> {
        let file = finding
            .files()
            .iter()
            .find(|file| file.role() == Some(Self::RESEARCH) && file.size() <= Self::LARGEST_TEXT);
        let Some(file) = file else {
            return Ok(None);
        };

        let download = match self.broker.file(finding.order_id(), finding.n(), file.name()).await {
            Ok(download) => download,
            Err(error) if error.is_refused_as("not_found") => return Ok(None),
            Err(error) => return Err(error),
        };
        let bytes = download.read_whole().await?;

        let counterparty = finding.holder().as_str();
        let order = finding.order_id().uuid();
        let research = match serde_json::from_slice::<ResearchIn>(&bytes) {
            Ok(research) => research,
            Err(error) => {
                warn!(%order, counterparty, %error, "research doesn't read");

                return Ok(None);
            }
        };

        let conclusion = match research.conclusion() {
            Ok(conclusion) => conclusion,
            Err(error) => {
                warn!(%order, counterparty, %error, "research concluded with a want no order can hold");

                return Ok(None);
            }
        };

        if conclusion.wants().is_empty() {
            warn!(%order, counterparty, "research concluded with nothing to look for");

            return Ok(None);
        }

        Ok(Some(conclusion))
    }

    // each candidate's text as its counterparty delivered it, without its links, which say nothing to a reader; empty for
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

    // the photo its counterparty put first, for each candidate that has one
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

    // the file of a finding that has this role, whole, unless it is too long to be text
    async fn file(&self, place: FindingPlace, role: &str) -> Result<Option<Vec<u8>>, BrokerError> {
        let Some(finding) = self.finding(place).await? else {
            return Ok(None);
        };
        let file = finding
            .files()
            .iter()
            .find(|file| file.role() == Some(role) && file.size() <= Self::LARGEST_TEXT);
        let Some(file) = file else {
            return Ok(None);
        };

        let download = self.broker.file(finding.order_id(), finding.n(), file.name()).await?;

        Ok(Some(download.read_whole().await?))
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
