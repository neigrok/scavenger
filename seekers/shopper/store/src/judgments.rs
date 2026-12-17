use async_trait::async_trait;
use shopper_actions::repositories::{JudgmentRepository, PutError, StoreError};
use shopper_domain::judgment::{
    Judgment, Judgments, Mark, Opinion, Reading, Ruling, Showing, Verdict,
};
use shopper_domain::request::RequestId;
use shopper_domain::sighting::{FindingPlace, ItemId, Sighting, TextDigest};
use sqlx::{QueryBuilder, SqlitePool};
use time::OffsetDateTime;
use uuid::Uuid;

pub struct JudgmentStore {
    pool: SqlitePool,
}

impl JudgmentStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[derive(sqlx::FromRow)]
struct JudgmentRow {
    request: String,
    item: String,
    seen_order: String,
    seen_slot: i64,
    seen_at: i64,
    title: String,
    url: Option<String>,
    text: String,
    reading: String,
    #[sqlx(flatten)]
    verdict: VerdictRow,
    mark: Option<String>,
    showing: String,
    version: u32,
}

// all of it, or none before the judge read the item; what it repeats and what changed are there only when they are so
#[derive(Default, sqlx::FromRow)]
struct VerdictRow {
    ruling: Option<String>,
    repeats: Option<String>,
    reason: Option<String>,
    change: Option<String>,
    recognized_by: Option<String>,
    judged_revision: Option<u32>,
    judged_order: Option<String>,
    judged_slot: Option<i64>,
    judged_text: Option<String>,
}

impl From<&Verdict> for VerdictRow {
    fn from(verdict: &Verdict) -> Self {
        let opinion = verdict.opinion();
        let (ruling, repeats) = match opinion.ruling() {
            Ruling::Fits => ("fits", None),
            Ruling::Misses => ("misses", None),
            Ruling::Repeats(item) => ("repeats", Some(item.to_string())),
        };

        Self {
            ruling: Some(ruling.to_owned()),
            repeats,
            reason: Some(opinion.reason().to_owned()),
            change: opinion.change().map(str::to_owned),
            recognized_by: Some(opinion.recognized_by().to_owned()),
            judged_revision: Some(verdict.revision()),
            judged_order: Some(verdict.place().order().to_string()),
            judged_slot: Some(verdict.place().slot() as i64),
            judged_text: Some(verdict.text().as_str().to_owned()),
        }
    }
}

impl From<&Judgment> for JudgmentRow {
    fn from(judgment: &Judgment) -> Self {
        let sighting = judgment.sighting();
        let reading = match judgment.reading() {
            Reading::Waiting => "waiting",
            Reading::Done => "done",
        };
        let mark = judgment.mark().map(|mark| match mark {
            Mark::Liked => "liked",
            Mark::Disliked => "disliked",
        });
        let showing = match judgment.showing() {
            Showing::Never => "never",
            Showing::Due => "due",
            Showing::Shown => "shown",
            Showing::DueAgain => "due_again",
        };

        Self {
            request: judgment.request().to_string(),
            item: judgment.item().to_string(),
            seen_order: sighting.place().order().to_string(),
            seen_slot: sighting.place().slot() as i64,
            seen_at: (sighting.seen_at().unix_timestamp_nanos() / 1_000_000) as i64,
            title: sighting.title().to_owned(),
            url: sighting.url().map(str::to_owned),
            text: sighting.text().as_str().to_owned(),
            reading: reading.to_owned(),
            verdict: judgment.verdict().map(VerdictRow::from).unwrap_or_default(),
            mark: mark.map(str::to_owned),
            showing: showing.to_owned(),
            version: judgment.version(),
        }
    }
}

impl TryFrom<JudgmentRow> for Judgment {
    type Error = StoreError;

    fn try_from(row: JudgmentRow) -> Result<Self, StoreError> {
        let unreadable = |reason: String| {
            StoreError::new(
                "read a judgment",
                &format!("{} for request {}: {reason}", row.item, row.request),
            )
        };
        let uuid = |id: &str| {
            Uuid::parse_str(id).map_err(|error| unreadable(format!("\"{id}\" is no uuid: {error}")))
        };

        let seen_at =
            OffsetDateTime::from_unix_timestamp_nanos(i128::from(row.seen_at) * 1_000_000)
                .map_err(|error| unreadable(format!("it was seen at {}: {error}", row.seen_at)))?;
        let sighting = Sighting::new(
            ItemId::new(uuid(&row.item)?),
            FindingPlace::new(uuid(&row.seen_order)?, row.seen_slot as u64),
            seen_at,
            &row.title,
            row.url.as_deref(),
            TextDigest::new(&row.text),
        );

        let reading = match row.reading.as_str() {
            "waiting" => Reading::Waiting,
            "done" => Reading::Done,
            other => return Err(unreadable(format!("its reading is called \"{other}\""))),
        };

        let kept = &row.verdict;
        let verdict = match (
            &kept.ruling,
            &kept.reason,
            &kept.recognized_by,
            kept.judged_revision,
            &kept.judged_order,
            kept.judged_slot,
            &kept.judged_text,
        ) {
            (None, None, None, None, None, None, None) => None,
            (
                Some(ruling),
                Some(reason),
                Some(recognized_by),
                Some(revision),
                Some(order),
                Some(slot),
                Some(text),
            ) => {
                let ruling = match (ruling.as_str(), &kept.repeats) {
                    ("fits", None) => Ruling::Fits,
                    ("misses", None) => Ruling::Misses,
                    ("repeats", Some(item)) => Ruling::Repeats(ItemId::new(uuid(item)?)),
                    (other, repeats) => {
                        return Err(unreadable(format!(
                            "its ruling is called \"{other}\", repeating {repeats:?}"
                        )));
                    }
                };
                let opinion = Opinion::new(ruling, reason, kept.change.as_deref(), recognized_by);
                let place = FindingPlace::new(uuid(order)?, slot as u64);

                Some(Verdict::new(
                    opinion,
                    revision,
                    place,
                    TextDigest::new(text),
                ))
            }
            _ => return Err(unreadable("half of its verdict is missing".to_owned())),
        };

        let mark = match row.mark.as_deref() {
            None => None,
            Some("liked") => Some(Mark::Liked),
            Some("disliked") => Some(Mark::Disliked),
            Some(other) => return Err(unreadable(format!("its mark is called \"{other}\""))),
        };
        let showing = match row.showing.as_str() {
            "never" => Showing::Never,
            "due" => Showing::Due,
            "shown" => Showing::Shown,
            "due_again" => Showing::DueAgain,
            other => return Err(unreadable(format!("its showing is called \"{other}\""))),
        };
        let request = RequestId::new(uuid(&row.request)?);

        Ok(Judgment::new(request, sighting).restored(reading, verdict, mark, showing, row.version))
    }
}

#[async_trait]
impl JudgmentRepository for JudgmentStore {
    async fn add(&self, judgment: &Judgment) -> Result<(), StoreError> {
        let row = JudgmentRow::from(judgment);

        sqlx::query(
            "INSERT INTO judgments (request, item, seen_order, seen_slot, seen_at, title, url, text, reading, \
             ruling, repeats, reason, change, recognized_by, judged_revision, judged_order, judged_slot, \
             judged_text, mark, showing, version) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(row.request)
        .bind(row.item)
        .bind(row.seen_order)
        .bind(row.seen_slot)
        .bind(row.seen_at)
        .bind(row.title)
        .bind(row.url)
        .bind(row.text)
        .bind(row.reading)
        .bind(row.verdict.ruling)
        .bind(row.verdict.repeats)
        .bind(row.verdict.reason)
        .bind(row.verdict.change)
        .bind(row.verdict.recognized_by)
        .bind(row.verdict.judged_revision)
        .bind(row.verdict.judged_order)
        .bind(row.verdict.judged_slot)
        .bind(row.verdict.judged_text)
        .bind(row.mark)
        .bind(row.showing)
        .bind(row.version)
        .execute(&self.pool)
        .await
        .map_err(|error| StoreError::new("keep a new judgment", &error.to_string()))?;

        Ok(())
    }

    async fn find(&self, request: RequestId, item: ItemId) -> Result<Option<Judgment>, StoreError> {
        let row = sqlx::query_as::<_, JudgmentRow>(
            "SELECT * FROM judgments WHERE request = ? AND item = ?",
        )
        .bind(request.to_string())
        .bind(item.to_string())
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| StoreError::new("find a judgment", &error.to_string()))?;

        row.map(Judgment::try_from).transpose()
    }

    async fn on_requests(&self, requests: &[RequestId]) -> Result<Judgments, StoreError> {
        let mut query = QueryBuilder::new("SELECT * FROM judgments WHERE request IN (");
        let mut ids = query.separated(", ");
        for request in requests {
            ids.push_bind(request.to_string());
        }
        query.push(") ORDER BY number");

        let rows = query
            .build_query_as::<JudgmentRow>()
            .fetch_all(&self.pool)
            .await
            .map_err(|error| StoreError::new("read requests' judgments", &error.to_string()))?;
        let judgments = rows.into_iter().map(Judgment::try_from).collect::<Result<_, _>>()?;

        Ok(Judgments::new(judgments))
    }

    async fn next_to_judge(&self, requests: &[RequestId]) -> Result<Option<Judgment>, StoreError> {
        let mut query =
            QueryBuilder::new("SELECT * FROM judgments WHERE reading = 'waiting' AND request IN (");
        let mut ids = query.separated(", ");
        for request in requests {
            ids.push_bind(request.to_string());
        }
        query.push(") ORDER BY seen_at, number LIMIT 1");

        let row =
            query.build_query_as::<JudgmentRow>().fetch_optional(&self.pool).await.map_err(
                |error| StoreError::new("find the next item to judge", &error.to_string()),
            )?;

        row.map(Judgment::try_from).transpose()
    }

    async fn next_to_show(&self, requests: &[RequestId]) -> Result<Option<Judgment>, StoreError> {
        let mut query = QueryBuilder::new(
            "SELECT * FROM judgments WHERE showing IN ('due', 'due_again') AND request IN (",
        );
        let mut ids = query.separated(", ");
        for request in requests {
            ids.push_bind(request.to_string());
        }
        query.push(") ORDER BY seen_at, number LIMIT 1");

        let row =
            query.build_query_as::<JudgmentRow>().fetch_optional(&self.pool).await.map_err(
                |error| StoreError::new("find the next item to show", &error.to_string()),
            )?;

        row.map(Judgment::try_from).transpose()
    }

    async fn put(&self, judgment: &Judgment) -> Result<(), PutError> {
        let row = JudgmentRow::from(judgment);

        let put = sqlx::query(
            "UPDATE judgments SET seen_order = ?, seen_slot = ?, seen_at = ?, title = ?, url = ?, text = ?, \
             reading = ?, ruling = ?, repeats = ?, reason = ?, change = ?, recognized_by = ?, \
             judged_revision = ?, judged_order = ?, judged_slot = ?, judged_text = ?, mark = ?, showing = ?, \
             version = version + 1 WHERE request = ? AND item = ? AND version = ?",
        )
        .bind(row.seen_order)
        .bind(row.seen_slot)
        .bind(row.seen_at)
        .bind(row.title)
        .bind(row.url)
        .bind(row.text)
        .bind(row.reading)
        .bind(row.verdict.ruling)
        .bind(row.verdict.repeats)
        .bind(row.verdict.reason)
        .bind(row.verdict.change)
        .bind(row.verdict.recognized_by)
        .bind(row.verdict.judged_revision)
        .bind(row.verdict.judged_order)
        .bind(row.verdict.judged_slot)
        .bind(row.verdict.judged_text)
        .bind(row.mark)
        .bind(row.showing)
        .bind(row.request)
        .bind(row.item)
        .bind(row.version)
        .execute(&self.pool)
        .await
        .map_err(|error| StoreError::new("put a judgment", &error.to_string()))?;

        if put.rows_affected() == 0 {
            return Err(PutError::Outdated(format!(
                "the judgment of {} for request {}",
                judgment.item(),
                judgment.request()
            )));
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use shopper_domain::message::MessageNumber;
    use shopper_domain::people::TelegramId;
    use shopper_domain::request::TurnId;
    use time::macros::datetime;

    use super::*;
    use crate::Database;

    #[tokio::test]
    async fn a_judgment_is_kept_whole_put_only_over_the_version_it_was_read_as_and_comes_next_by_when_it_was_seen()
     {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("shopper.db");
        let database = Database::open(&path, TelegramId::new(111)).await.unwrap();
        let judgments = database.judgments();

        let turn = TurnId::new(
            TelegramId::new(111),
            TelegramId::new(100),
            MessageNumber::new(8),
        );
        let sofas = turn.request(1);
        let seen = |n: u64, url| {
            let place = FindingPlace::new(Uuid::from_u128(1), n);
            let at = datetime!(2026-01-05 10:00:00.125 UTC) + time::Duration::minutes(n as i64);
            let text = TextDigest::new(&format!("sha-{n}"));

            Sighting::new(
                ItemId::referenced("big-shop", &format!("sofa-{n}")),
                place,
                at,
                &format!("Sofa {n}"),
                url,
                text,
            )
        };

        // kept in another order than they were seen, so both queues go by the sightings
        let third = Judgment::new(sofas, seen(3, None));
        let second = Judgment::new(sofas, seen(2, None));
        let first = Judgment::new(sofas, seen(1, Some("https://shop.test/sofa-1")));
        for judgment in [&third, &second, &first] {
            judgments.add(judgment).await.unwrap();
        }
        let first_to_judge = judgments.next_to_judge(&[sofas]).await.unwrap();

        // a request nobody asks about, whose item was seen before them all
        let elsewhere = Judgment::new(turn.request(2), seen(0, None));
        judgments.add(&elsewhere).await.unwrap();
        let first_of_both = judgments.next_to_judge(&[sofas, turn.request(2)]).await.unwrap();

        let cheaper = Opinion::new(
            Ruling::Fits,
            "Grey, as you asked",
            Some("Down to 400 AED"),
            "3 seats",
        );
        let repeats = Opinion::new(
            Ruling::Repeats(first.item()),
            "The same sofa",
            None,
            "3 seats",
        );
        let first_judged = first.clone().judged(cheaper, 4).marked(Mark::Liked);
        let second_judged = second.clone().judged(repeats, 4);
        let elsewhere_fits = Opinion::new(Ruling::Fits, "Blue, as you asked", None, "2 seats");
        judgments.put(&first_judged).await.unwrap();
        judgments.put(&second_judged).await.unwrap();
        judgments.put(&elsewhere.clone().judged(elsewhere_fits, 1)).await.unwrap();
        let outdated = judgments.put(&first).await;

        let on_sofas = judgments.on_requests(&[sofas]).await.unwrap();
        assert_eq!(first_to_judge, Some(first.clone()));
        assert_eq!(first_of_both, Some(elsewhere));
        assert_eq!(
            outdated,
            Err(PutError::Outdated(format!(
                "the judgment of {} for request {sofas}",
                first.item()
            )))
        );
        assert_eq!(
            on_sofas,
            Judgments::new(vec![
                first_judged.clone().with_version(2),
                second_judged.with_version(2),
                third.clone()
            ])
        );
        assert_eq!(
            judgments.next_to_judge(&[sofas]).await.unwrap(),
            Some(third)
        );
        assert_eq!(
            judgments.next_to_show(&[sofas]).await.unwrap(),
            Some(first_judged.with_version(2))
        );
        assert_eq!(judgments.next_to_show(&[]).await.unwrap(), None);
        assert_eq!(
            judgments.on_requests(&[]).await.unwrap(),
            Judgments::default()
        );
    }
}
