use async_trait::async_trait;

use crate::error::DBError;
use crate::sqlite::Sqlite;

pub struct Message {
    pub id: i64,
    pub room_id: i64,
    pub login: String,
    pub content: String,
    pub created_at: String,
}

#[async_trait]
pub trait MessageRepository {
    async fn create_message(
        &self,
        room_id: i64,
        login: &str,
        content: &str,
    ) -> Result<Message, DBError>;
    async fn find_by_room(&self, room_id: i64, limit: u32) -> Result<Vec<Message>, DBError>;
    async fn find_before(
        &self,
        room_id: i64,
        before_id: i64,
        limit: u32,
    ) -> Result<Vec<Message>, DBError>;
    /// Messages posted strictly after `since` (SQLite TEXT datetime), capped at `limit`.
    async fn find_since(
        &self,
        room_id: i64,
        since: &str,
        limit: u32,
    ) -> Result<Vec<Message>, DBError>;
}

#[async_trait]
impl MessageRepository for Sqlite {
    async fn create_message(
        &self,
        room_id: i64,
        login: &str,
        content: &str,
    ) -> Result<Message, DBError> {
        let row = sqlx::query_as!(
            Message,
            "INSERT INTO messages (room_id, login, content)
             VALUES (?, ?, ?)
             RETURNING id as 'id!', room_id as 'room_id!', login, content, created_at",
            room_id,
            login,
            content,
        )
        .fetch_one(&self.pool)
        .await?;

        Ok(row)
    }

    async fn find_by_room(&self, room_id: i64, limit: u32) -> Result<Vec<Message>, DBError> {
        let rows = sqlx::query_as!(
            Message,
            "SELECT id as 'id!', room_id as 'room_id!', login, content, created_at
             FROM messages
             WHERE room_id = ?
             ORDER BY id DESC
             LIMIT ?",
            room_id,
            limit,
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rows)
    }

    async fn find_before(
        &self,
        room_id: i64,
        before_id: i64,
        limit: u32,
    ) -> Result<Vec<Message>, DBError> {
        let rows = sqlx::query_as!(
            Message,
            "SELECT id as 'id!', room_id as 'room_id!', login, content, created_at
             FROM messages
             WHERE room_id = ? AND id < ?
             ORDER BY id DESC
             LIMIT ?",
            room_id,
            before_id,
            limit,
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rows)
    }

    async fn find_since(
        &self,
        room_id: i64,
        since: &str,
        limit: u32,
    ) -> Result<Vec<Message>, DBError> {
        let rows = sqlx::query_as!(
            Message,
            "SELECT id as 'id!', room_id as 'room_id!', login, content, created_at
             FROM messages
             WHERE room_id = ? AND datetime(created_at) > datetime(?)
             ORDER BY id ASC
             LIMIT ?",
            room_id,
            since,
            limit,
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rows)
    }
}
