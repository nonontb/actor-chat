use thiserror::Error;

#[derive(Error, Debug)]
pub enum DBError {
    #[error("Database Error: {0}")]
    DatabaseError(#[from] sqlx::Error),

    #[error("Database Error: {0}")]
    MigrationError(#[from] sqlx::migrate::MigrateError),

    #[error("No entry found for {field}={value}")]
    NoRecord { field: String, value: String },

    #[error("No row for {0} entity")]
    EmptyResult(String),

    #[error("{0} already exists")]
    AlreadyExists(String),
}
