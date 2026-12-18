use async_trait::async_trait;
use shopper_actions::repositories::{CommitError, ErrandRepository, StoreError};
use shopper_domain::candidate::Candidate;
use shopper_domain::errand::{Errand, ErrandId, Stage};
use shopper_domain::goal::Goal;
use shopper_domain::people::TelegramId;
use shopper_domain::picks::{Ending, Shortlist};
use shopper_domain::research::Research;
use shopper_domain::search::Search;
use shopper_domain::watch::{Round, Watch};
use sqlx::{SqliteConnection, SqlitePool};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::candidates::CandidateTable;
use crate::documents::{
    EndingDocument, GoalDocument, ResearchDocument, RoundDocument, SearchDocument,
    ShortlistDocument, WatchDocument, milliseconds, read, time, written,
};

pub struct ErrandStore {
    pool: SqlitePool,
}

#[derive(sqlx::FromRow)]
struct ErrandRow {
    id: String,
    person: i64,
    goal: String,
    research: Option<String>,
    searches: String,
    stage: String,
    research_round: Option<u32>,
    shortlist: Option<String>,
    ending: Option<String>,
    round: Option<String>,
    watch: Option<String>,
    watching: bool,
    wakes_at: Option<i64>,
    started_at: i64,
    version: u32,
}

impl ErrandRow {
    fn new(errand: &Errand) -> Result<Self, StoreError> {
        let searches = errand.searches().iter().map(SearchDocument::from).collect::<Vec<_>>();

        let (stage, research_round, round, shortlist, ending) = match errand.stage() {
            Stage::Researching(research_round) => {
                ("researching", Some(*research_round), None, None, None)
            }
            Stage::LookingUp { round, .. } => ("looking_up", Some(*round), None, None, None),
            Stage::Searching { .. } => ("searching", None, None, None, None),
            Stage::Sifting(round) => ("sifting", None, Some(round), None, None),
            Stage::Comparing(round, shortlist) => {
                ("comparing", None, Some(round), Some(shortlist), None)
            }
            Stage::Answering(round, ending) => ("answering", None, Some(round), None, Some(ending)),
            Stage::Answered(ending) => ("answered", None, None, None, Some(ending)),
            Stage::Stopped => ("stopped", None, None, None, None),
        };
        let research = errand.research().map(|research| written(&ResearchDocument::from(research)));
        let shortlist = shortlist.map(|shortlist| written(&ShortlistDocument::from(shortlist)));
        let ending = ending.map(|ending| written(&EndingDocument::from(ending)));
        let round = round.and_then(RoundDocument::new).map(|round| written(&round));
        let watch = errand.watch().map(|watch| written(&WatchDocument::from(watch)));

        Ok(Self {
            id: errand.id().to_string(),
            person: errand.person().value(),
            goal: written(&GoalDocument::from(errand.goal()))?,
            research: research.transpose()?,
            searches: written(&searches)?,
            stage: stage.to_owned(),
            research_round,
            shortlist: shortlist.transpose()?,
            ending: ending.transpose()?,
            round: round.transpose()?,
            watch: watch.transpose()?,
            watching: errand.is_watched(),
            wakes_at: errand.wakes_at().map(milliseconds),
            started_at: milliseconds(errand.started_at()),
            version: errand.version(),
        })
    }

    fn id(&self) -> Result<ErrandId, StoreError> {
        let id = Uuid::parse_str(&self.id).map_err(|error| {
            let reason = format!("its id \"{}\" is no uuid: {error}", self.id);
            StoreError::new("read an errand", &reason)
        })?;

        Ok(ErrandId::new(id))
    }

    fn errand(self, candidates: Vec<Candidate>) -> Result<Errand, StoreError> {
        let id = self.id()?;
        let unreadable =
            |reason: &str| StoreError::new("read an errand", &format!("{id} {reason}"));

        let goal = Goal::from(read::<GoalDocument>(&self.goal)?);
        let research = self.research.as_deref().map(read::<ResearchDocument>).transpose()?;
        let research = research.map(Research::from);
        let searches = read::<Vec<SearchDocument>>(&self.searches)?
            .into_iter()
            .map(Search::try_from)
            .collect::<Result<Vec<_>, _>>()?;

        let shortlist = self.shortlist.as_deref().map(read::<ShortlistDocument>).transpose()?;
        let shortlist = shortlist.map(Shortlist::from);
        let ending = self.ending.as_deref().map(read::<EndingDocument>).transpose()?;
        let ending = ending.map(Ending::from);
        // a round from before there were rounds is the first
        let round = self.round.as_deref().map(read::<RoundDocument>).transpose()?;
        let round = round.map_or(Round::First, Round::from);
        let watch = self.watch.as_deref().map(read::<WatchDocument>).transpose()?;
        let watch = watch.map(Watch::try_from).transpose()?;
        // only a search wakes at a time of its own: the others' is their watch's
        let stage = match (self.stage.as_str(), self.wakes_at, shortlist, ending) {
            ("researching", _, None, None) => match self.research_round {
                Some(round) => Stage::Researching(round),
                None => return Err(unreadable("is researching, in no round")),
            },
            ("looking_up", Some(wakes_at), None, None) => match self.research_round {
                Some(round) => Stage::LookingUp {
                    round,
                    wakes_at: time(wakes_at)?,
                },
                None => return Err(unreadable("is looking up, for no round")),
            },
            ("searching", Some(wakes_at), None, None) => Stage::Searching {
                wakes_at: time(wakes_at)?,
            },
            ("sifting", _, None, None) => Stage::Sifting(round),
            ("comparing", _, Some(shortlist), None) => Stage::Comparing(round, shortlist),
            ("answering", _, None, Some(ending)) => Stage::Answering(round, ending),
            ("answered", _, None, Some(ending)) => Stage::Answered(ending),
            ("stopped", _, None, None) => Stage::Stopped,
            (other, _, _, _) => {
                return Err(unreadable(&format!(
                    "is {other}, with what another stage goes on with"
                )));
            }
        };

        let person = TelegramId::new(self.person);
        let started = Errand::new(id, person, goal, time(self.started_at)?);

        Ok(started.restored(research, stage, searches, candidates, watch, self.version))
    }
}

impl ErrandStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn insert(
        connection: &mut SqliteConnection,
        errand: &Errand,
    ) -> Result<(), CommitError> {
        let row = ErrandRow::new(errand)?;

        let inserted = sqlx::query(
            "INSERT INTO errands \
             (id, person, goal, research, searches, stage, research_round, shortlist, ending, round, watch, watching, \
             wakes_at, started_at, version) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT (id) DO NOTHING",
        )
        .bind(row.id)
        .bind(row.person)
        .bind(row.goal)
        .bind(row.research)
        .bind(row.searches)
        .bind(row.stage)
        .bind(row.research_round)
        .bind(row.shortlist)
        .bind(row.ending)
        .bind(row.round)
        .bind(row.watch)
        .bind(row.watching)
        .bind(row.wakes_at)
        .bind(row.started_at)
        .bind(row.version)
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a new errand", &error.to_string()))?;

        match inserted.rows_affected() {
            0 => Err(CommitError::OutdatedErrand(errand.id())),
            _ => Ok(()),
        }
    }

    pub async fn replace(
        connection: &mut SqliteConnection,
        errand: &Errand,
    ) -> Result<(), CommitError> {
        let row = ErrandRow::new(errand)?;

        let replaced = sqlx::query(
            "UPDATE errands SET goal = ?, research = ?, searches = ?, stage = ?, research_round = ?, shortlist = ?, \
             ending = ?, round = ?, watch = ?, watching = ?, wakes_at = ?, version = ? WHERE id = ? AND version = ?",
        )
        .bind(row.goal)
        .bind(row.research)
        .bind(row.searches)
        .bind(row.stage)
        .bind(row.research_round)
        .bind(row.shortlist)
        .bind(row.ending)
        .bind(row.round)
        .bind(row.watch)
        .bind(row.watching)
        .bind(row.wakes_at)
        .bind(row.version)
        .bind(row.id)
        .bind(row.version - 1)
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a changed errand", &error.to_string()))?;

        match replaced.rows_affected() {
            0 => Err(CommitError::OutdatedErrand(errand.id())),
            _ => Ok(()),
        }
    }

    // the errands of these rows, each with its candidates as they stood when its row was read
    async fn whole(
        connection: &mut SqliteConnection,
        rows: Vec<ErrandRow>,
    ) -> Result<Vec<Errand>, StoreError> {
        let mut errands = Vec::new();

        for row in rows {
            let candidates = CandidateTable::by_errand(connection, row.id()?).await?;
            errands.push(row.errand(candidates)?);
        }

        Ok(errands)
    }
}

#[async_trait]
impl ErrandRepository for ErrandStore {
    async fn find(&self, id: ErrandId) -> Result<Option<Errand>, StoreError> {
        let failed = |error: sqlx::Error| StoreError::new("find an errand", &error.to_string());
        let mut snapshot = self.pool.begin().await.map_err(failed)?;

        let rows = sqlx::query_as::<_, ErrandRow>("SELECT * FROM errands WHERE id = ?")
            .bind(id.to_string())
            .fetch_all(&mut *snapshot)
            .await
            .map_err(failed)?;

        Ok(Self::whole(&mut snapshot, rows).await?.pop())
    }

    async fn open(&self, person: TelegramId) -> Result<Vec<Errand>, StoreError> {
        let failed = |error: sqlx::Error| {
            StoreError::new("read a person's open errands", &error.to_string())
        };
        let mut snapshot = self.pool.begin().await.map_err(failed)?;

        let rows = sqlx::query_as::<_, ErrandRow>(
            "SELECT * FROM errands WHERE person = ? AND (stage NOT IN ('answered', 'stopped') OR watching = 1) \
             ORDER BY number",
        )
        .bind(person.value())
        .fetch_all(&mut *snapshot)
        .await
        .map_err(failed)?;

        Self::whole(&mut snapshot, rows).await
    }

    async fn recent(&self, person: TelegramId, most: usize) -> Result<Vec<Errand>, StoreError> {
        let failed =
            |error: sqlx::Error| StoreError::new("read a person's errands", &error.to_string());
        let mut snapshot = self.pool.begin().await.map_err(failed)?;

        let rows = sqlx::query_as::<_, ErrandRow>(
            "SELECT * FROM (SELECT * FROM errands WHERE person = ? ORDER BY number DESC LIMIT ?) ORDER BY number",
        )
        .bind(person.value())
        .bind(most as i64)
        .fetch_all(&mut *snapshot)
        .await
        .map_err(failed)?;

        Self::whole(&mut snapshot, rows).await
    }

    async fn waking(&self, now: OffsetDateTime) -> Result<Vec<ErrandId>, StoreError> {
        let ids = sqlx::query_scalar::<_, String>(
            "SELECT id FROM errands WHERE wakes_at <= ? ORDER BY wakes_at, number",
        )
        .bind(milliseconds(now))
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("find the errands to wake", &error.to_string()))?;

        ids.iter()
            .map(|id| match Uuid::parse_str(id) {
                Ok(id) => Ok(ErrandId::new(id)),
                Err(error) => Err(StoreError::new(
                    "find the errands to wake",
                    &format!("the id \"{id}\" is no uuid: {error}"),
                )),
            })
            .collect()
    }

    async fn next_waking(&self) -> Result<Option<OffsetDateTime>, StoreError> {
        let next = sqlx::query_scalar::<_, Option<i64>>("SELECT MIN(wakes_at) FROM errands")
            .fetch_one(&self.pool)
            .await
            .map_err(|error| StoreError::new("find the next errand to wake", &error.to_string()))?;

        next.map(time).transpose()
    }
}
