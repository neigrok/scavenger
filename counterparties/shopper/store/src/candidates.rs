use shopper_actions::repositories::StoreError;
use shopper_domain::candidate::{Candidate, CandidateNumber, Find, FindingPlace, ItemId, Mark};
use shopper_domain::errand::ErrandId;
use shopper_domain::search::{CounterpartyId, OrderId};
use sqlx::SqliteConnection;
use uuid::Uuid;

use crate::documents::{read, written};

// the candidates of every errand, read and written together with the errand they belong to
pub struct CandidateTable;

#[derive(sqlx::FromRow)]
struct CandidateRow {
    number: u32,
    item: String,
    counterparty: String,
    found_order: String,
    found_slot: i64,
    title: String,
    url: Option<String>,
    orders: String,
    mark: Option<String>,
}

impl CandidateRow {
    fn new(candidate: &Candidate) -> Result<Self, StoreError> {
        let find = candidate.find();
        let orders = candidate.orders().iter().map(|order| order.uuid()).collect::<Vec<_>>();
        let mark = candidate.mark().map(|mark| match mark {
            Mark::Liked => "liked",
            Mark::Disliked => "disliked",
        });

        Ok(Self {
            number: candidate.number().value(),
            item: find.item().uuid().to_string(),
            counterparty: find.counterparty().as_str().to_owned(),
            found_order: find.place().order().uuid().to_string(),
            found_slot: find.place().slot() as i64,
            title: find.title().to_owned(),
            url: find.url().map(str::to_owned),
            orders: written(&orders)?,
            mark: mark.map(str::to_owned),
        })
    }
}

impl TryFrom<CandidateRow> for Candidate {
    type Error = StoreError;

    fn try_from(row: CandidateRow) -> Result<Self, StoreError> {
        let unreadable = |reason: String| StoreError::new("read a candidate", &reason);

        let id = |text: &str| {
            Uuid::parse_str(text)
                .map_err(|error| unreadable(format!("\"{text}\" is no uuid: {error}")))
        };
        let item = ItemId::new(id(&row.item)?);
        let place = FindingPlace::new(OrderId::new(id(&row.found_order)?), row.found_slot as u64);
        let orders = read::<Vec<Uuid>>(&row.orders)?.into_iter().map(OrderId::new);
        let mark = match row.mark.as_deref() {
            None => None,
            Some("liked") => Some(Mark::Liked),
            Some("disliked") => Some(Mark::Disliked),
            Some(other) => return Err(unreadable(format!("it has a mark called \"{other}\""))),
        };

        let counterparty = CounterpartyId::new(&row.counterparty);
        let find = Find::new(item, counterparty, place, &row.title, row.url.as_deref());
        let candidate = Candidate::new(CandidateNumber::new(row.number), find);

        Ok(candidate.restored(orders.collect(), mark))
    }
}

impl CandidateTable {
    pub async fn by_errand(
        connection: &mut SqliteConnection,
        errand: ErrandId,
    ) -> Result<Vec<Candidate>, StoreError> {
        let rows = sqlx::query_as::<_, CandidateRow>(
            "SELECT number, item, counterparty, found_order, found_slot, title, url, orders, mark FROM candidates \
             WHERE errand = ? ORDER BY number",
        )
        .bind(errand.to_string())
        .fetch_all(connection)
        .await
        .map_err(|error| StoreError::new("read an errand's candidates", &error.to_string()))?;

        rows.into_iter().map(Candidate::try_from).collect()
    }

    pub async fn put(
        connection: &mut SqliteConnection,
        errand: ErrandId,
        candidate: &Candidate,
    ) -> Result<(), StoreError> {
        let row = CandidateRow::new(candidate)?;

        sqlx::query(
            "INSERT INTO candidates \
             (errand, number, item, counterparty, found_order, found_slot, title, url, orders, mark) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT (errand, number) DO UPDATE SET \
             counterparty = excluded.counterparty, found_order = excluded.found_order, found_slot = excluded.found_slot, \
             title = excluded.title, url = excluded.url, orders = excluded.orders, mark = excluded.mark",
        )
        .bind(errand.to_string())
        .bind(row.number)
        .bind(row.item)
        .bind(row.counterparty)
        .bind(row.found_order)
        .bind(row.found_slot)
        .bind(row.title)
        .bind(row.url)
        .bind(row.orders)
        .bind(row.mark)
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a candidate", &error.to_string()))?;

        Ok(())
    }
}
