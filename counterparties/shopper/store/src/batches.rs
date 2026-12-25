use async_trait::async_trait;
use shopper_actions::repositories::{Batches, CommitError, StoreError};
use shopper_domain::batch::{Batch, Write};
use sqlx::SqlitePool;

use crate::answers::AnswerStore;
use crate::checks::CheckStore;
use crate::choices::ChoiceStore;
use crate::entries::EntryStore;
use crate::facts::FactStore;
use crate::kinds::KindStore;
use crate::listings::ListingStore;
use crate::messages::MessageStore;
use crate::notices::NoticeStore;
use crate::people::PersonStore;
use crate::purchases::PurchaseStore;
use crate::seller_answers::SellerAnswerStore;
use crate::sessions::SessionStore;
use crate::task_reports::TaskReportStore;
use crate::task_searches::TaskSearchStore;
use crate::tasks::TaskStore;
use crate::watch_schedules::WatchScheduleStore;

pub struct BatchStore {
    pool: SqlitePool,
}

impl BatchStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl Batches for BatchStore {
    async fn commit(&self, batch: &Batch) -> Result<(), CommitError> {
        if batch.writes().is_empty() {
            return Ok(());
        }
        let failed = |error: sqlx::Error| StoreError::new("keep a batch", &error.to_string());
        let mut transaction = self.pool.begin_with("BEGIN IMMEDIATE").await.map_err(failed)?;
        for write in batch.writes() {
            match write {
                Write::Message(message) => MessageStore::insert(&mut transaction, message).await?,
                Write::NewPerson(person) => PersonStore::insert(&mut transaction, person).await?,
                Write::ChangedPerson(person) => {
                    PersonStore::replace(&mut transaction, person).await?
                }
                Write::NewSession(session) => {
                    SessionStore::insert(&mut transaction, session).await?
                }
                Write::ChangedSession(session) => {
                    SessionStore::replace(&mut transaction, session).await?
                }
                Write::Entry(entry) => EntryStore::insert(&mut transaction, entry).await?,
                Write::Answer(answer) => AnswerStore::insert(&mut transaction, answer).await?,
                Write::Notice(notice) => NoticeStore::insert(&mut transaction, notice).await?,
                Write::TakenNotice(notice) => NoticeStore::take(&mut transaction, notice).await?,
                Write::RememberedFact(fact) => FactStore::remember(&mut transaction, fact).await?,
                Write::ForgottenFact { person, text } => {
                    FactStore::forget(&mut transaction, *person, text).await?
                }
                Write::NewTask(task) => TaskStore::insert(&mut transaction, task).await?,
                Write::ChangedTask(task) => TaskStore::replace(&mut transaction, task).await?,
                Write::NewSearch(search) => {
                    TaskSearchStore::insert(&mut transaction, search).await?
                }
                Write::ChangedSearch(search) => {
                    TaskSearchStore::replace(&mut transaction, search).await?
                }
                Write::Listing(listing) => ListingStore::put(&mut transaction, listing).await?,
                Write::NewPurchase(purchase) => {
                    PurchaseStore::insert(&mut transaction, purchase).await?
                }
                Write::ChangedPurchase(purchase) => {
                    PurchaseStore::replace(&mut transaction, purchase).await?
                }
                Write::NewChoice(choice) => ChoiceStore::insert(&mut transaction, choice).await?,
                Write::ChangedChoice(choice) => {
                    ChoiceStore::replace(&mut transaction, choice).await?
                }
                Write::NewKind(kind) => KindStore::insert(&mut transaction, kind).await?,
                Write::ChangedKind(kind) => KindStore::replace(&mut transaction, kind).await?,
                Write::Check(check) => CheckStore::put(&mut transaction, check).await?,
                Write::SellerAnswer(answer) => {
                    SellerAnswerStore::put(&mut transaction, answer).await?
                }
                Write::TaskReport(report) => {
                    TaskReportStore::insert(&mut transaction, report).await?
                }
                Write::NewWatch(watch) => {
                    WatchScheduleStore::insert(&mut transaction, watch).await?
                }
                Write::ChangedWatch(watch) => {
                    WatchScheduleStore::replace(&mut transaction, watch).await?
                }
            }
        }
        transaction.commit().await.map_err(failed)?;
        Ok(())
    }
}
