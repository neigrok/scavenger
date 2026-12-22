use async_trait::async_trait;
use maintenance_actions::repositories::{CommitError, QuestionRepository, StoreError};
use maintenance_domain::ids::{ChatMessage, ClientId, QuestionId, QuestionKey};
use maintenance_domain::question::{Form, Question, QuestionState};
use serde::{Deserialize, Serialize};
use sqlx::{SqliteConnection, SqlitePool};

pub struct QuestionStore {
    pool: SqlitePool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum FormRow {
    Written { secret: bool },
    Chosen { choices: Vec<String> },
}

#[derive(sqlx::FromRow)]
struct QuestionRow {
    id: String,
    asker: String,
    key: String,
    text: String,
    form: String,
    shown: Option<i64>,
    state: String,
    version: i64,
}

impl QuestionRow {
    fn new(question: &Question) -> Result<Self, StoreError> {
        let form = match question.form() {
            Form::Written { secret } => FormRow::Written { secret: *secret },
            Form::Chosen { choices } => FormRow::Chosen {
                choices: choices.clone(),
            },
        };
        let form = serde_json::to_string(&form)
            .map_err(|error| StoreError::new("write a question's form", &error.to_string()))?;
        let state = match question.state() {
            QuestionState::Open => "open",
            QuestionState::Answered => "answered",
        };

        Ok(Self {
            id: question.id().uuid().to_string(),
            asker: question.asker().as_str().to_owned(),
            key: question.key().as_str().to_owned(),
            text: question.text().to_owned(),
            form,
            shown: question.shown().map(ChatMessage::value),
            state: state.to_owned(),
            version: i64::from(question.version()),
        })
    }
}

impl TryFrom<QuestionRow> for Question {
    type Error = StoreError;

    fn try_from(row: QuestionRow) -> Result<Self, StoreError> {
        let unread =
            |reason: String| StoreError::new(&format!("read question {}", row.id), &reason);

        let key = QuestionKey::new(&row.key).map_err(|error| unread(error.to_string()))?;
        let form = match serde_json::from_str::<FormRow>(&row.form) {
            Ok(FormRow::Written { secret }) => Form::Written { secret },
            Ok(FormRow::Chosen { choices }) => Form::Chosen { choices },
            Err(error) => {
                return Err(unread(format!(
                    "its form {:?} doesn't read: {error}",
                    row.form
                )));
            }
        };
        let state = match row.state.as_str() {
            "open" => QuestionState::Open,
            "answered" => QuestionState::Answered,
            other => return Err(unread(format!("its state {other:?} is none known"))),
        };
        let version = u32::try_from(row.version)
            .map_err(|error| unread(format!("its version {} doesn't fit: {error}", row.version)))?;

        Ok(Question::restored(
            ClientId::new(&row.asker),
            key,
            &row.text,
            form,
            row.shown.map(ChatMessage::new),
            state,
            version,
        ))
    }
}

impl QuestionStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    // a question kept by the same key stays as it was
    pub async fn insert(
        connection: &mut SqliteConnection,
        question: &Question,
    ) -> Result<(), CommitError> {
        let row = QuestionRow::new(question)?;

        sqlx::query(
            "INSERT INTO questions (id, asker, key, text, form, shown, state, version) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT DO NOTHING",
        )
        .bind(row.id)
        .bind(row.asker)
        .bind(row.key)
        .bind(row.text)
        .bind(row.form)
        .bind(row.shown)
        .bind(row.state)
        .bind(row.version)
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a new question", &error.to_string()))?;

        Ok(())
    }

    pub async fn replace(
        connection: &mut SqliteConnection,
        question: &Question,
    ) -> Result<(), CommitError> {
        let row = QuestionRow::new(question)?;

        let replaced = sqlx::query(
            "UPDATE questions SET text = ?, form = ?, shown = ?, state = ?, version = ? \
             WHERE id = ? AND version = ?",
        )
        .bind(row.text)
        .bind(row.form)
        .bind(row.shown)
        .bind(row.state)
        .bind(row.version)
        .bind(row.id)
        .bind(row.version - 1)
        .execute(connection)
        .await
        .map_err(|error| StoreError::new("keep a changed question", &error.to_string()))?;

        match replaced.rows_affected() {
            0 => Err(CommitError::OutdatedQuestion(question.id())),
            _ => Ok(()),
        }
    }
}

#[async_trait]
impl QuestionRepository for QuestionStore {
    async fn find(&self, id: QuestionId) -> Result<Option<Question>, StoreError> {
        let row = sqlx::query_as::<_, QuestionRow>("SELECT * FROM questions WHERE id = ?")
            .bind(id.uuid().to_string())
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| StoreError::new("find a question", &error.to_string()))?;

        row.map(Question::try_from).transpose()
    }

    async fn shown_as(&self, message: ChatMessage) -> Result<Option<Question>, StoreError> {
        let row = sqlx::query_as::<_, QuestionRow>("SELECT * FROM questions WHERE shown = ?")
            .bind(message.value())
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| {
                StoreError::new("find the question a message shows", &error.to_string())
            })?;

        row.map(Question::try_from).transpose()
    }

    async fn open_for_words(&self) -> Result<Vec<Question>, StoreError> {
        let rows = sqlx::query_as::<_, QuestionRow>(
            "SELECT * FROM questions \
             WHERE state = 'open' AND json_extract(form, '$.written') IS NOT NULL ORDER BY rowid",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| {
            StoreError::new("find the questions waiting for words", &error.to_string())
        })?;

        rows.into_iter().map(Question::try_from).collect()
    }
}
