use crate::error::DBError;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool};
use std::str::FromStr;

#[derive(Debug, Clone)]
pub struct Sqlite {
    pub pool: SqlitePool,
}

impl Sqlite {
    pub async fn new(path: &str) -> Result<Sqlite, DBError> {
        let opts = SqliteConnectOptions::from_str(path)?.create_if_missing(true);
        let pool = SqlitePool::connect_with(opts).await?;

        // Embed and run migrations at startup
        sqlx::migrate!("../../migrations")
            .run(&pool)
            .await
            .map_err(|err| DBError::MigrationError(err))?;

        Ok(Self { pool })
    }
}
