use std::collections::HashMap;

use shopper_domain::buying::check::Check;
use shopper_domain::buying::dossier::Dossier;
use shopper_domain::buying::kind::Kind;
use shopper_domain::buying::prospects::Prospects;
use shopper_domain::buying::purchase::{Purchase, Undecided};
use shopper_domain::buying::ranking::Ranking;
use shopper_domain::coverage::Coverage;
use shopper_domain::listing::{Listing, ListingNumber};
use shopper_domain::task::TaskId;

use crate::repositories::StoreError;
use crate::tasks::TaskTables;

// a purchase with every offer found for it, and all that is known of each
#[derive(Clone, Debug)]
pub struct PurchaseReading {
    purchase: Purchase,
    listings: Vec<Listing>,
    kinds: Vec<Kind>,
    checks: Vec<Check>,
    dossiers: Vec<Dossier>,
    coverage: Coverage,
}

impl PurchaseReading {
    pub fn purchase(&self) -> &Purchase {
        &self.purchase
    }

    pub fn dossiers(&self) -> &[Dossier] {
        &self.dossiers
    }

    pub fn coverage(&self) -> &Coverage {
        &self.coverage
    }

    pub fn ranking(&self) -> Result<Ranking, Undecided> {
        self.purchase.ranking(&self.dossiers)
    }

    pub fn prospects(&self, ranking: &Ranking) -> Result<Prospects, Undecided> {
        self.purchase.prospects(ranking, &self.dossiers)
    }

    // the same offers, were the purchase decided another way
    pub fn dossiers_of(&self, purchase: &Purchase) -> Vec<Dossier> {
        purchase.dossiers(&self.listings, &self.kinds, &self.checks)
    }

    pub fn listing(&self, number: ListingNumber) -> Option<&Listing> {
        self.listings.iter().find(|listing| listing.number() == number)
    }

    pub fn dossier(&self, number: ListingNumber) -> Option<&Dossier> {
        self.dossiers.iter().find(|dossier| dossier.listing() == number)
    }

    // how an offer is named in a line: its number and what its seller calls it
    pub fn title(&self, number: ListingNumber) -> String {
        const LONGEST: usize = 60;

        let title = self.listing(number).map_or("", Listing::title);
        let title = title.chars().take(LONGEST).collect::<String>();

        format!("#{} \"{}\"", number.value(), title.trim())
    }
}

// a task that only finds something out is read as a purchase nobody has decided yet
pub struct ReadPurchase<'a> {
    tables: TaskTables<'a>,
}

impl<'a> ReadPurchase<'a> {
    pub fn new(tables: TaskTables<'a>) -> Self {
        Self { tables }
    }

    pub async fn run(&self, task: TaskId) -> Result<PurchaseReading, StoreError> {
        let bought = self.tables.bought;
        let purchase = bought.purchases.find(task).await?.unwrap_or_else(|| Purchase::new(task));
        let listings = self.tables.listings.by_task(task).await?;
        let kinds = bought.kinds.all().await?;
        let checks = bought.checks.by_task(task).await?;
        let searches = self.tables.searches.by_task(task).await?;

        let mut found = HashMap::new();
        for listing in &listings {
            let source = (listing.place().order(), listing.counterparty().clone());
            *found.entry(source).or_default() += 1;
        }
        let found = found
            .into_iter()
            .map(|((order, counterparty), count)| (order, counterparty, count))
            .collect::<Vec<_>>();

        let dossiers = purchase.dossiers(&listings, &kinds, &checks);
        let coverage = Coverage::new(&searches, &found);

        Ok(PurchaseReading {
            purchase,
            listings,
            kinds,
            checks,
            dossiers,
            coverage,
        })
    }
}
