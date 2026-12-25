use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use shopper_domain::buying::offer::Money;
use shopper_domain::buying::value::Number;
use shopper_domain::choosing::choice::Wake;
use shopper_domain::choosing::pick::{Pick, Picked, Role};
use shopper_domain::listing::ListingNumber;

use crate::buying_documents::MoneyDocument;

#[derive(Serialize, Deserialize)]
pub struct NumbersDocument(Vec<u32>);

impl From<&BTreeSet<ListingNumber>> for NumbersDocument {
    fn from(numbers: &BTreeSet<ListingNumber>) -> Self {
        Self(numbers.iter().map(|number| number.value()).collect())
    }
}

impl From<NumbersDocument> for BTreeSet<ListingNumber> {
    fn from(document: NumbersDocument) -> Self {
        document.0.into_iter().map(ListingNumber::new).collect()
    }
}

#[derive(Serialize, Deserialize)]
pub struct WakeDocument {
    query: String,
    known: NumbersDocument,
}

impl From<&Wake> for WakeDocument {
    fn from(wake: &Wake) -> Self {
        Self {
            query: wake.query().to_owned(),
            known: NumbersDocument::from(wake.known()),
        }
    }
}

impl From<WakeDocument> for Wake {
    fn from(document: WakeDocument) -> Self {
        Wake::new(&document.query, document.known.into())
    }
}

#[derive(Serialize, Deserialize)]
pub struct PickDocument {
    words: String,
    offers: Vec<PickedDocument>,
    seen: usize,
    unfinished: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct PickedDocument {
    listing: u32,
    role: RoleDocument,
    name: String,
    price: Option<MoneyDocument>,
    usual_price: Option<f64>,
    cost_a_year: Option<f64>,
    speaks_for: Vec<String>,
    speaks_against: Vec<String>,
    to_ask: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RoleDocument {
    Take,
    Nearest,
    Next,
    AskFirst,
}

impl From<Role> for RoleDocument {
    fn from(role: Role) -> Self {
        match role {
            Role::Take => Self::Take,
            Role::Nearest => Self::Nearest,
            Role::Next => Self::Next,
            Role::AskFirst => Self::AskFirst,
        }
    }
}

impl From<RoleDocument> for Role {
    fn from(document: RoleDocument) -> Self {
        match document {
            RoleDocument::Take => Role::Take,
            RoleDocument::Nearest => Role::Nearest,
            RoleDocument::Next => Role::Next,
            RoleDocument::AskFirst => Role::AskFirst,
        }
    }
}

impl From<&Picked> for PickedDocument {
    fn from(offer: &Picked) -> Self {
        Self {
            listing: offer.listing().value(),
            role: offer.role().into(),
            name: offer.name().to_owned(),
            price: offer.price().map(MoneyDocument::from),
            usual_price: offer.usual_price().map(|price| price.amount().value()),
            cost_a_year: offer.cost_a_year().map(|cost| cost.amount().value()),
            speaks_for: offer.speaks_for().to_vec(),
            speaks_against: offer.speaks_against().to_vec(),
            to_ask: offer.to_ask().to_vec(),
        }
    }
}

impl From<PickedDocument> for Picked {
    fn from(document: PickedDocument) -> Self {
        let listing = ListingNumber::new(document.listing);
        let usual_price = document.usual_price.map(Number::new);
        let cost_a_year = document.cost_a_year.map(Number::new);

        Picked::new(listing, document.role.into(), &document.name)
            .priced(document.price.map(Money::from))
            .estimated_at(usual_price, cost_a_year)
            .argued(
                document.speaks_for,
                document.speaks_against,
                document.to_ask,
            )
    }
}

impl From<&Pick> for PickDocument {
    fn from(pick: &Pick) -> Self {
        Self {
            words: pick.words().to_owned(),
            offers: pick.offers().iter().map(PickedDocument::from).collect(),
            seen: pick.seen(),
            unfinished: pick.unfinished().to_vec(),
        }
    }
}

impl From<PickDocument> for Pick {
    fn from(document: PickDocument) -> Self {
        let offers = document.offers.into_iter().map(Picked::from).collect();

        Pick::new(&document.words, offers, document.seen, document.unfinished)
    }
}
