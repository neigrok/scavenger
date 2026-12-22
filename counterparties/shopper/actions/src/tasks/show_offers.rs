use shopper_domain::answer::Showing;
use shopper_domain::buying::advice::Advice;
use shopper_domain::listing::ListingNumber;
use shopper_domain::people::TelegramId;
use shopper_domain::task::TaskId;

use crate::repositories::StoreError;
use crate::tasks::TaskTables;

#[derive(Debug, thiserror::Error)]
pub enum ShowError {
    #[error("this person has no task {0}")]
    Unknown(TaskId),
    #[error("task {0} has advised no offer")]
    NoAdvice(TaskId),
    #[error("task {task} has no listing #{number}, it found {found}")]
    UnknownListing {
        task: TaskId,
        number: u32,
        found: usize,
    },
    #[error("1 to {most} listings are shown at a time, not {asked}")]
    Count { asked: usize, most: usize },
    #[error(transparent)]
    Store(#[from] StoreError),
}

// what an answer is to show after its words: the offers a task last advised, or listings it found
pub struct ShowOffers<'a> {
    tables: TaskTables<'a>,
}

impl<'a> ShowOffers<'a> {
    const MOST_LISTINGS: usize = 5;

    pub fn new(tables: TaskTables<'a>) -> Self {
        Self { tables }
    }

    pub async fn advised(&self, person: TelegramId, id: TaskId) -> Result<Vec<Showing>, ShowError> {
        let task = self.tables.tasks.find(id).await?;
        if task.is_none_or(|task| task.person() != person) {
            return Err(ShowError::Unknown(id));
        }

        let reports = self.tables.reports.by_task(id).await?;
        let advice = reports.iter().rev().find_map(|report| report.body().advice());
        let offers = advice.map(Advice::offers).filter(|offers| !offers.is_empty());
        let Some(offers) = offers else {
            return Err(ShowError::NoAdvice(id));
        };

        Ok(offers.iter().map(|offer| Showing::Advised(id, offer.listing())).collect())
    }

    pub async fn listings(
        &self,
        person: TelegramId,
        id: TaskId,
        numbers: &[ListingNumber],
    ) -> Result<Vec<Showing>, ShowError> {
        if numbers.is_empty() || numbers.len() > Self::MOST_LISTINGS {
            return Err(ShowError::Count {
                asked: numbers.len(),
                most: Self::MOST_LISTINGS,
            });
        }
        let task = self.tables.tasks.find(id).await?;
        if task.is_none_or(|task| task.person() != person) {
            return Err(ShowError::Unknown(id));
        }

        let found = self.tables.listings.by_task(id).await?;
        let unknown =
            numbers.iter().find(|number| found.iter().all(|listing| listing.number() != **number));
        if let Some(number) = unknown {
            return Err(ShowError::UnknownListing {
                task: id,
                number: number.value(),
                found: found.len(),
            });
        }

        Ok(numbers.iter().map(|number| Showing::Listing(id, *number)).collect())
    }
}
