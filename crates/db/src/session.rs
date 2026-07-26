use crate::error::DBError;
use crate::sqlite::Sqlite;
use async_trait::async_trait;
use uuid::Uuid;

pub struct Session {
    pub id: i64,
    pub login: String,
    pub token: String,
    pub created_at: String,
}

#[async_trait]
pub trait SessionRepository {
    async fn create_session(&self, login: &str) -> Result<Session, DBError>;
    async fn has_active_session(&self, token: &str) -> Result<Option<Session>, DBError>;
    async fn delete_session(&self, id: i64) -> Result<u64, DBError>;
    async fn clear_sessions(&self) -> Result<u64, DBError>;
}

#[async_trait]
impl SessionRepository for Sqlite {
    async fn create_session(&self, login: &str) -> Result<Session, DBError> {
        let token_str = Uuid::new_v4().to_string();
        let row = sqlx::query_as!(
            Session,
            "INSERT INTO sessions (login, token) VALUES (?, ?) RETURNING id as 'id!', login, token,  created_at",
            login, token_str,
        )
        .fetch_one(&self.pool)
        .await?;

        Ok(row)
    }

    async fn has_active_session(&self, token: &str) -> Result<Option<Session>, DBError> {
        let row = sqlx::query_as!(
            Session,
            "SELECT id as 'id!', login, token, created_at FROM sessions WHERE token = ? AND datetime(created_at) > datetime('now', '-24 hours')",
            token
        )
        .fetch_optional(&self.pool)
        .await?;

        Ok(row)
    }

    async fn delete_session(&self, id: i64) -> Result<u64, DBError> {
        let res = sqlx::query!("DELETE FROM sessions WHERE id = ?", id)
            .execute(&self.pool)
            .await?;

        if res.rows_affected() == 0 {
            return Err(DBError::NoRecord {
                field: String::from("session"),
                value: String::from(format!("{id}")),
            });
        }
        Ok(res.rows_affected())
    }

    async fn clear_sessions(&self) -> Result<u64, DBError> {
        let res = sqlx::query!("DELETE FROM sessions")
            .execute(&self.pool)
            .await?;

        Ok(res.rows_affected())
    }
}
