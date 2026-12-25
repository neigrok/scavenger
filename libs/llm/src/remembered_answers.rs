use async_trait::async_trait;
use sqlx::SqlitePool;

use crate::PromptDigest;
use crate::remembering::{Memory, MemoryError};

// one model's answers that read, by the sha256 of the prompt that asked for each, in the table
// `remembered_answers` of its app's own SQLite file, which that app's migrations make
pub struct RememberedAnswers {
    pool: SqlitePool,
    model: String,
}

impl RememberedAnswers {
    pub fn new(pool: SqlitePool, model: &str) -> Self {
        Self {
            pool,
            model: model.to_owned(),
        }
    }
}

#[async_trait]
impl Memory for RememberedAnswers {
    async fn recall(&self, prompt: &PromptDigest) -> Result<Option<String>, MemoryError> {
        sqlx::query_scalar("SELECT answer FROM remembered_answers WHERE model = ? AND prompt = ?")
            .bind(&self.model)
            .bind(prompt.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| {
                MemoryError::new(&format!(
                    "{}'s answer to prompt {} can't be read: {error}",
                    self.model,
                    prompt.as_str()
                ))
            })
    }

    async fn remember(&self, prompt: &PromptDigest, answer: &str) -> Result<(), MemoryError> {
        sqlx::query(
            "INSERT INTO remembered_answers (model, prompt, answer) VALUES (?, ?, ?) \
             ON CONFLICT (model, prompt) DO UPDATE SET answer = excluded.answer",
        )
        .bind(&self.model)
        .bind(prompt.as_str())
        .bind(answer)
        .execute(&self.pool)
        .await
        .map_err(|error| {
            MemoryError::new(&format!(
                "{}'s answer to prompt {} can't be kept: {error}",
                self.model,
                prompt.as_str()
            ))
        })?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use sqlx::sqlite::SqlitePoolOptions;

    use super::*;
    use crate::Prompt;

    #[tokio::test]
    async fn an_answer_is_recalled_by_its_model_and_prompt_and_the_latest_one_stands() {
        let pool =
            SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::query(
            "CREATE TABLE remembered_answers (model TEXT NOT NULL, prompt TEXT NOT NULL, \
             answer TEXT NOT NULL, PRIMARY KEY (model, prompt))",
        )
        .execute(&pool)
        .await
        .unwrap();

        let opus = RememberedAnswers::new(pool.clone(), "claude-opus-5-6 at high effort");
        let sonnet = RememberedAnswers::new(pool, "claude-sonnet-5-6 at high effort");

        let sofa = Prompt::new(
            "read the order".to_owned(),
            "the reference".to_owned(),
            r#"{"want":"a sofa"}"#.to_owned(),
            json!({ "type": "object" }),
        )
        .digest();
        let table = Prompt::new(
            "read the order".to_owned(),
            "the reference".to_owned(),
            r#"{"want":"a table"}"#.to_owned(),
            json!({ "type": "object" }),
        )
        .digest();

        opus.remember(&sofa, "an answer that no longer reads").await.unwrap();
        opus.remember(&sofa, "the answer asked again").await.unwrap();

        let recalled = [
            opus.recall(&sofa).await.unwrap(),
            opus.recall(&table).await.unwrap(),
            sonnet.recall(&sofa).await.unwrap(),
        ];
        assert_eq!(
            recalled,
            [Some("the answer asked again".to_owned()), None, None]
        );
    }
}
