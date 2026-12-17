use async_trait::async_trait;
use shopper_actions::repositories::{PutError, RequestRepository, StoreError};
use shopper_domain::people::TelegramId;
use shopper_domain::request::{LatestChange, Request, RequestId, RequestState, Terms};
use sqlx::SqlitePool;
use uuid::Uuid;

pub struct RequestStore {
    pool: SqlitePool,
}

impl RequestStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[derive(sqlx::FromRow)]
struct RequestRow {
    id: String,
    person: i64,
    terms: String,
    notes: String,
    state: String,
    revision: u32,
    runs: u32,
    latest_change: String,
    version: u32,
}

impl From<&Request> for RequestRow {
    fn from(request: &Request) -> Self {
        let state = match request.state() {
            RequestState::Searching => "searching",
            RequestState::Paused => "paused",
            RequestState::Ended => "ended",
        };
        let latest_change = match request.latest_change() {
            LatestChange::Owed => "owed",
            LatestChange::Taken => "taken",
        };

        Self {
            id: request.id().to_string(),
            person: request.person().value(),
            terms: request.terms().json().to_owned(),
            notes: request.notes().to_owned(),
            state: state.to_owned(),
            revision: request.revision(),
            runs: request.runs(),
            latest_change: latest_change.to_owned(),
            version: request.version(),
        }
    }
}

impl TryFrom<RequestRow> for Request {
    type Error = StoreError;

    fn try_from(row: RequestRow) -> Result<Self, StoreError> {
        let unreadable = |reason: String| StoreError::new("read a request", &reason);

        let id = Uuid::parse_str(&row.id)
            .map_err(|error| unreadable(format!("its id \"{}\" is no uuid: {error}", row.id)))?;
        let state = match row.state.as_str() {
            "searching" => RequestState::Searching,
            "paused" => RequestState::Paused,
            "ended" => RequestState::Ended,
            other => return Err(unreadable(format!("{id} has a state called \"{other}\""))),
        };
        let latest_change = match row.latest_change.as_str() {
            "owed" => LatestChange::Owed,
            "taken" => LatestChange::Taken,
            other => {
                return Err(unreadable(format!(
                    "{id} has a latest change called \"{other}\""
                )));
            }
        };

        let started = Request::new(
            RequestId::new(id),
            TelegramId::new(row.person),
            Terms::new(&row.terms),
            &row.notes,
        );

        Ok(started.restored(state, row.revision, row.runs, latest_change, row.version))
    }
}

#[async_trait]
impl RequestRepository for RequestStore {
    async fn add(&self, request: &Request) -> Result<Request, StoreError> {
        let failed = |error: sqlx::Error| StoreError::new("keep a new request", &error.to_string());
        let row = RequestRow::from(request);

        sqlx::query(
            "INSERT INTO requests (id, person, terms, notes, state, revision, runs, latest_change, version) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT (id) DO NOTHING",
        )
        .bind(&row.id)
        .bind(row.person)
        .bind(row.terms)
        .bind(row.notes)
        .bind(row.state)
        .bind(row.revision)
        .bind(row.runs)
        .bind(row.latest_change)
        .bind(row.version)
        .execute(&self.pool)
        .await
        .map_err(failed)?;

        let kept = sqlx::query_as::<_, RequestRow>("SELECT * FROM requests WHERE id = ?")
            .bind(&row.id)
            .fetch_one(&self.pool)
            .await
            .map_err(failed)?;

        Request::try_from(kept)
    }

    async fn find(&self, person: TelegramId, id: RequestId) -> Result<Option<Request>, StoreError> {
        let row =
            sqlx::query_as::<_, RequestRow>("SELECT * FROM requests WHERE person = ? AND id = ?")
                .bind(person.value())
                .bind(id.to_string())
                .fetch_optional(&self.pool)
                .await
                .map_err(|error| StoreError::new("find a request", &error.to_string()))?;

        row.map(Request::try_from).transpose()
    }

    async fn by_id(&self, id: RequestId) -> Result<Option<Request>, StoreError> {
        let row = sqlx::query_as::<_, RequestRow>("SELECT * FROM requests WHERE id = ?")
            .bind(id.to_string())
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| StoreError::new("find a request", &error.to_string()))?;

        row.map(Request::try_from).transpose()
    }

    async fn all_live(&self) -> Result<Vec<Request>, StoreError> {
        let rows = sqlx::query_as::<_, RequestRow>(
            "SELECT * FROM requests WHERE state <> 'ended' ORDER BY number",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read everyone's requests", &error.to_string()))?;

        rows.into_iter().map(Request::try_from).collect()
    }

    async fn searching(&self) -> Result<Vec<Request>, StoreError> {
        let rows = sqlx::query_as::<_, RequestRow>(
            "SELECT * FROM requests WHERE state = 'searching' ORDER BY number",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read the searching requests", &error.to_string()))?;

        rows.into_iter().map(Request::try_from).collect()
    }

    async fn live(&self, person: TelegramId) -> Result<Vec<Request>, StoreError> {
        let rows = sqlx::query_as::<_, RequestRow>(
            "SELECT * FROM requests WHERE person = ? AND state <> 'ended' ORDER BY number",
        )
        .bind(person.value())
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read a person's requests", &error.to_string()))?;

        rows.into_iter().map(Request::try_from).collect()
    }

    async fn owed(&self) -> Result<Vec<Request>, StoreError> {
        let rows = sqlx::query_as::<_, RequestRow>(
            "SELECT * FROM requests WHERE latest_change = 'owed' ORDER BY number",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("find the requests to send", &error.to_string()))?;

        rows.into_iter().map(Request::try_from).collect()
    }

    async fn put(&self, request: &Request) -> Result<(), PutError> {
        let row = RequestRow::from(request);

        let put = sqlx::query(
            "UPDATE requests SET terms = ?, notes = ?, state = ?, revision = ?, runs = ?, latest_change = ?, \
             version = version + 1 WHERE id = ? AND version = ?",
        )
        .bind(row.terms)
        .bind(row.notes)
        .bind(row.state)
        .bind(row.revision)
        .bind(row.runs)
        .bind(row.latest_change)
        .bind(row.id)
        .bind(row.version)
        .execute(&self.pool)
        .await
        .map_err(|error| StoreError::new("put a request", &error.to_string()))?;

        if put.rows_affected() == 0 {
            return Err(PutError::Outdated(format!("request {}", request.id())));
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::slice;

    use shopper_domain::message::MessageNumber;
    use shopper_domain::request::{Change, TurnId};

    use super::*;
    use crate::Database;

    #[tokio::test]
    async fn a_request_is_added_once_put_only_over_the_version_it_was_read_as_and_listed_by_what_it_owes()
     {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("shopper.db");
        let john = TelegramId::new(100);
        let jane = TelegramId::new(200);
        let turn = TurnId::new(TelegramId::new(111), john, MessageNumber::new(8));
        let sofa_terms = Terms::new(r#"{"want":"sofa"}"#);
        let sofa = Request::new(turn.request(1), john, sofa_terms, "No leather");
        let bike = Request::new(turn.request(2), john, Terms::new(r#"{"want":"bike"}"#), "");
        let desk = Request::new(turn.request(3), john, Terms::new(r#"{"want":"desk"}"#), "");

        let database = Database::open(&path, TelegramId::new(111)).await.unwrap();
        let requests = database.requests();

        let added = requests.add(&sofa).await.unwrap();
        requests.add(&bike).await.unwrap();
        requests.add(&desk).await.unwrap();
        let lamp = Request::new(sofa.id(), john, Terms::new(r#"{"want":"lamp"}"#), "");
        let added_again = requests.add(&lamp).await.unwrap();

        // its notes and then its terms change, so its revision, runs and version all differ
        let no_leather = Change::Revise {
            terms: None,
            notes: Some("No leather, no wheels".to_owned()),
        };
        let grey = Change::Revise {
            terms: Some(Terms::new(r#"{"want":"grey sofa"}"#)),
            notes: None,
        };
        let revised = sofa.clone().changed(&no_leather).unwrap().changed(&grey).unwrap();
        requests.put(&revised).await.unwrap();
        let outdated = requests.put(&sofa.clone().taken()).await;
        let kept = requests.find(john, sofa.id()).await.unwrap().unwrap();

        requests.put(&kept.clone().taken()).await.unwrap();
        let bike_ended = bike.changed(&Change::End).unwrap();
        requests.put(&bike_ended).await.unwrap();
        let live = requests.live(john).await.unwrap();
        let owed = requests.owed().await.unwrap();
        let janes = requests.find(jane, sofa.id()).await.unwrap();

        let desk_paused = desk.clone().changed(&Change::Pause).unwrap();
        requests.put(&desk_paused).await.unwrap();
        let live_once_paused = requests.all_live().await.unwrap();
        let searching = requests.searching().await.unwrap();

        assert_eq!([&added, &added_again], [&sofa, &sofa]);
        assert_eq!(
            outdated,
            Err(PutError::Outdated(format!("request {}", sofa.id())))
        );
        assert_eq!(kept, revised.with_version(2));
        assert_eq!(live, [kept.clone().taken().with_version(3), desk.clone()]);
        assert_eq!(owed, [bike_ended.with_version(2), desk]);
        assert_eq!(janes, None);

        let sofa_now = kept.taken().with_version(3);
        let desk_now = desk_paused.with_version(2);
        assert_eq!(searching, slice::from_ref(&sofa_now));
        assert_eq!(live_once_paused, [sofa_now, desk_now.clone()]);
        assert_eq!(requests.by_id(desk_now.id()).await.unwrap(), Some(desk_now));
    }
}
