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
                value: id.to_string(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sqlite::Sqlite;
    use crate::user::UserRepository;

    async fn in_memory_db() -> Sqlite {
        Sqlite::new("sqlite::memory:").await.expect("in-memory DB setup failed")
    }

    /// Helper: create a user then open a session for them.
    async fn setup_session(db: &Sqlite, login: &str) -> Session {
        db.create_user(login, login, "pw").await.unwrap();
        db.create_session(login).await.unwrap()
    }

    // ── create / lookup ───────────────────────────────────────────────────────

    #[tokio::test]
    async fn create_session_returns_a_uuid_token() {
        let db = in_memory_db().await;
        let session = setup_session(&db, "alice").await;

        assert!(!session.token.is_empty());
        // UUID v4 format: 8-4-4-4-12
        assert_eq!(session.token.len(), 36, "token should be a UUID string");
        assert_eq!(session.login, "alice");
    }

    #[tokio::test]
    async fn has_active_session_returns_session_for_valid_token() {
        let db = in_memory_db().await;
        let session = setup_session(&db, "alice").await;

        let found = db.has_active_session(&session.token).await.unwrap();
        assert!(found.is_some(), "fresh session must be active");
        assert_eq!(found.unwrap().login, "alice");
    }

    #[tokio::test]
    async fn has_active_session_returns_none_for_unknown_token() {
        let db = in_memory_db().await;

        let result = db.has_active_session("00000000-0000-0000-0000-000000000000").await.unwrap();
        assert!(result.is_none(), "unknown token must return None");
    }

    // ── TTL: expired session ──────────────────────────────────────────────────

    #[tokio::test]
    async fn has_active_session_returns_none_for_expired_token() {
        let db = in_memory_db().await;
        db.create_user("bob", "bob", "pw").await.unwrap();

        // Insert a session with created_at forced 25 hours in the past
        let token = uuid::Uuid::new_v4().to_string();
        sqlx::query!(
            "INSERT INTO sessions (login, token, created_at) VALUES (?, ?, datetime('now', '-25 hours'))",
            "bob",
            token,
        )
        .execute(&db.pool)
        .await
        .unwrap();

        let result = db.has_active_session(&token).await.unwrap();
        assert!(result.is_none(), "session older than 24 h must be rejected");
    }

    #[tokio::test]
    async fn has_active_session_returns_session_for_token_within_ttl() {
        let db = in_memory_db().await;
        db.create_user("carol", "carol", "pw").await.unwrap();

        // 23 hours old — still within the 24 h TTL
        let token = uuid::Uuid::new_v4().to_string();
        sqlx::query!(
            "INSERT INTO sessions (login, token, created_at) VALUES (?, ?, datetime('now', '-23 hours'))",
            "carol",
            token,
        )
        .execute(&db.pool)
        .await
        .unwrap();

        let result = db.has_active_session(&token).await.unwrap();
        assert!(result.is_some(), "session younger than 24 h must still be active");
    }

    // ── logout / delete ───────────────────────────────────────────────────────

    #[tokio::test]
    async fn delete_session_invalidates_the_token() {
        let db = in_memory_db().await;
        let session = setup_session(&db, "alice").await;

        // Token is active before deletion
        assert!(db.has_active_session(&session.token).await.unwrap().is_some());

        db.delete_session(session.id).await.unwrap();

        // Token must no longer be found
        let result = db.has_active_session(&session.token).await.unwrap();
        assert!(result.is_none(), "deleted session must no longer be active");
    }

    #[tokio::test]
    async fn delete_session_returns_no_record_for_unknown_id() {
        let db = in_memory_db().await;

        let err = db.delete_session(9999).await.unwrap_err();
        assert!(
            matches!(err, DBError::NoRecord { .. }),
            "expected NoRecord, got: {err}"
        );
    }
}
