use shopper_domain::buying::purchase::Undecided;
use shopper_domain::buying::ranking::{Place, Ranking};
use shopper_domain::buying::value::Value;
use shopper_domain::listing::ListingNumber;
use shopper_domain::task::TaskId;

use crate::purchases::read_purchase::{PurchaseReading, ReadPurchase};
use crate::repositories::StoreError;
use crate::tasks::TaskTables;

#[derive(Debug, thiserror::Error)]
pub enum RankOffersError {
    #[error(transparent)]
    Undecided(#[from] Undecided),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// every offer of a purchase judged by its criteria: who leads and why, what keeps the rest out, and what is still to be
// found out before the lead can be trusted
pub struct RankOffers<'a> {
    tables: TaskTables<'a>,
}

impl<'a> RankOffers<'a> {
    const SHOWN: usize = 12;
    const MOST_GAPS: usize = 12;

    pub fn new(tables: TaskTables<'a>) -> Self {
        Self { tables }
    }

    pub async fn run(
        &self,
        task: TaskId,
        asked: &[ListingNumber],
    ) -> Result<String, RankOffersError> {
        let reading = ReadPurchase::new(self.tables).run(task).await?;
        let ranking = reading.ranking()?;

        Ok(Self::words(&reading, &ranking, asked))
    }

    // the ranking as the agent reads it, with where each offer it asked about stands
    pub fn words(reading: &PurchaseReading, ranking: &Ranking, asked: &[ListingNumber]) -> String {
        let mut parts = vec![format!(
            "{} offers: {} within the limits, {} out. By source: {}.",
            reading.dossiers().len(),
            ranking.places().len(),
            ranking.excluded().len(),
            reading.coverage().words()
        )];

        let places = ranking.places().iter().take(Self::SHOWN).enumerate();
        let places =
            places.map(|(index, place)| format!("{}. {}", index + 1, place_line(reading, place)));
        parts.extend(places);

        let reasons = ranking.reasons();
        if !reasons.is_empty() {
            let reasons =
                reasons.iter().map(|(reason, count)| format!("{} ({count})", reason.words()));
            parts.push(format!(
                "Kept out by: {}.",
                reasons.collect::<Vec<_>>().join("; ")
            ));
        }

        let gaps = ranking.gaps().iter().take(Self::MOST_GAPS).map(|gap| {
            let of = gap.kind().unwrap_or("offers of no kind told");

            format!("{} of {of} ({})", gap.variable(), gap.listings().len())
        });
        let gaps = gaps.collect::<Vec<_>>();
        if !gaps.is_empty() {
            parts.push(format!(
                "Nobody says, among the first twenty: {}.",
                gaps.join("; ")
            ));
        }

        let hinges = ranking.hinges();
        if !hinges.is_empty() {
            let hinges = hinges.iter().map(|hinge| {
                format!(
                    "were {} nothing to them, {} would lead",
                    hinge.variable(),
                    reading.title(hinge.leads_without())
                )
            });
            parts.push(format!(
                "What the lead rests on: {}. Ask them about it if their own words don't settle how much it matters.",
                hinges.collect::<Vec<_>>().join("; ")
            ));
        }

        for number in asked {
            let place = ranking.places().iter().position(|place| place.listing() == *number);
            let stands = match (place, ranking.exclusion(*number)) {
                (Some(index), _) => {
                    format!(
                        "{}. {}",
                        index + 1,
                        place_line(reading, &ranking.places()[index])
                    )
                }
                (None, Some(out)) => {
                    let value = out.value().map(|value| format!(", and it is {value}"));

                    format!(
                        "{} is out: {}{}.",
                        reading.title(*number),
                        out.reason().words(),
                        value.unwrap_or_default()
                    )
                }
                (None, None) => format!("There is no offer #{}.", number.value()),
            };
            parts.push(stands);
        }

        parts.join("\n")
    }
}

fn place_line(reading: &PurchaseReading, place: &Place) -> String {
    let parts = place.parts().iter().map(|part| {
        let value = part.known().map(|known| known.value());
        let value = value.map_or("nobody says".to_owned(), Value::to_string);
        let worth = part.worth().map_or("?".to_owned(), |worth| worth.value().to_string());

        format!("{} {value} → {worth} ×{}", part.variable(), part.weight())
    });
    let is_read = match place.is_checked() {
        true => "read whole",
        false => "not read whole yet",
    };
    let unsaid = place.unsaid().iter().filter(|limit| limit.is_asked_for());
    let unsaid = unsaid.map(ToString::to_string).collect::<Vec<_>>();
    let unsaid = match unsaid.as_slice() {
        [] => String::new(),
        unsaid => format!("; it doesn't say whether {}", unsaid.join(", ")),
    };
    let doubts = match place.doubts() {
        [] => String::new(),
        doubts => format!("; doubts: {}", doubts.join("; ")),
    };

    format!(
        "{} {}/100, {is_read}: {}{unsaid}{doubts}",
        reading.title(place.listing()),
        place.score().value(),
        parts.collect::<Vec<_>>().join(", ")
    )
}
