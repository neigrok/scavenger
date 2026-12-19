use async_trait::async_trait;
use maintenance_actions::repositories::{CommandRepository, StoreError};
use maintenance_domain::command::Command;
use maintenance_domain::ids::{ClientId, CommandName};
use sqlx::SqlitePool;

pub struct CommandStore {
    pool: SqlitePool,
}

#[derive(sqlx::FromRow)]
struct CommandRow {
    name: String,
    client: String,
    about: String,
}

impl TryFrom<CommandRow> for Command {
    type Error = StoreError;

    fn try_from(row: CommandRow) -> Result<Self, StoreError> {
        let name = CommandName::new(&row.name)
            .map_err(|error| StoreError::new("read a command", &error.to_string()))?;

        Ok(Command::new(name, ClientId::new(&row.client), &row.about))
    }
}

impl CommandStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl CommandRepository for CommandStore {
    async fn all(&self) -> Result<Vec<Command>, StoreError> {
        let rows = sqlx::query_as::<_, CommandRow>("SELECT * FROM commands ORDER BY client, rowid")
            .fetch_all(&self.pool)
            .await
            .map_err(|error| StoreError::new("find the commands", &error.to_string()))?;

        rows.into_iter().map(Command::try_from).collect()
    }

    // a name another client took meanwhile is refused by the table's key
    async fn put(&self, client: &ClientId, commands: &[Command]) -> Result<(), StoreError> {
        let failed =
            |error: sqlx::Error| StoreError::new("keep a client's commands", &error.to_string());
        let mut transaction = self.pool.begin_with("BEGIN IMMEDIATE").await.map_err(failed)?;

        sqlx::query("DELETE FROM commands WHERE client = ?")
            .bind(client.as_str())
            .execute(&mut *transaction)
            .await
            .map_err(failed)?;

        for command in commands {
            sqlx::query("INSERT INTO commands (name, client, about) VALUES (?, ?, ?)")
                .bind(command.name().as_str())
                .bind(command.client().as_str())
                .bind(command.about())
                .execute(&mut *transaction)
                .await
                .map_err(failed)?;
        }

        transaction.commit().await.map_err(failed)?;

        Ok(())
    }
}
