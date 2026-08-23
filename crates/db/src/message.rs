use async_trait::async_trait;

use crate::error::DBError;
use crate::sqlite::Sqlite;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::room::RoomRepository;
    use crate::sqlite::Sqlite;
    use crate::user::UserRepository;

    async fn in_memory_db() -> Sqlite {
        Sqlite::new("sqlite::memory:").await.expect("in-memory DB setup failed")
    }

    /// Creates a user + room and returns the room id. Messages have FK on both.
    async fn setup(db: &Sqlite) -> i64 {
        db.create_user("Alice", "alice", "pw").await.unwrap();
        db.create_room("general").await.unwrap().id
    }

    // ── create ────────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn create_message_returns_inserted_row() {
        let db = in_memory_db().await;
        let room_id = setup(&db).await;

        let msg = db.create_message(room_id, "alice", "hello").await.unwrap();

        assert!(msg.id > 0);
        assert_eq!(msg.room_id, room_id);
        assert_eq!(msg.login, "alice");
        assert_eq!(msg.content, "hello");
        assert!(!msg.created_at.is_empty());
    }

    // ── find_by_room ──────────────────────────────────────────────────────────

    #[tokio::test]
    async fn find_by_room_returns_messages_in_desc_order() {
        let db = in_memory_db().await;
        let room_id = setup(&db).await;

        db.create_message(room_id, "alice", "first").await.unwrap();
        db.create_message(room_id, "alice", "second").await.unwrap();
        db.create_message(room_id, "alice", "third").await.unwrap();

        let messages = db.find_by_room(room_id, 10).await.unwrap();
        assert_eq!(messages.len(), 3);
        // Descending order: latest id is first
        assert!(messages[0].id > messages[1].id);
        assert!(messages[1].id > messages[2].id);
    }

    #[tokio::test]
    async fn find_by_room_respects_limit() {
        let db = in_memory_db().await;
        let room_id = setup(&db).await;

        for i in 0..5 {
            db.create_message(room_id, "alice", &format!("msg {i}")).await.unwrap();
        }

        let messages = db.find_by_room(room_id, 3).await.unwrap();
        assert_eq!(messages.len(), 3);
    }

    #[tokio::test]
    async fn find_by_room_empty_returns_empty_vec() {
        let db = in_memory_db().await;
        let room_id = setup(&db).await;

        let messages = db.find_by_room(room_id, 10).await.unwrap();
        assert!(messages.is_empty());
    }

    // ── find_before ───────────────────────────────────────────────────────────

    #[tokio::test]
    async fn find_before_returns_only_older_messages() {
        let db = in_memory_db().await;
        let room_id = setup(&db).await;

        let m1 = db.create_message(room_id, "alice", "oldest").await.unwrap();
        let m2 = db.create_message(room_id, "alice", "middle").await.unwrap();
        let m3 = db.create_message(room_id, "alice", "latest").await.unwrap();

        // Cursor at m3: should return m1 and m2
        let older = db.find_before(room_id, m3.id, 10).await.unwrap();
        assert_eq!(older.len(), 2);
        let ids: Vec<i64> = older.iter().map(|m| m.id).collect();
        assert!(ids.contains(&m1.id));
        assert!(ids.contains(&m2.id));
        assert!(!ids.contains(&m3.id));
    }

    #[tokio::test]
    async fn find_before_with_no_older_returns_empty() {
        let db = in_memory_db().await;
        let room_id = setup(&db).await;

        let m1 = db.create_message(room_id, "alice", "only").await.unwrap();

        let older = db.find_before(room_id, m1.id, 10).await.unwrap();
        assert!(older.is_empty(), "no messages before the first one");
    }

    // ── find_since ────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn find_since_returns_only_newer_messages() {
        let db = in_memory_db().await;
        let room_id = setup(&db).await;

        // Insert a message with a fixed old timestamp
        sqlx::query!(
            "INSERT INTO messages (room_id, login, content, created_at) VALUES (?, ?, ?, ?)",
            room_id, "alice", "old msg", "2020-01-01 00:00:00"
        )
        .execute(&db.pool)
        .await
        .unwrap();

        let new_msg = db.create_message(room_id, "alice", "new msg").await.unwrap();

        let since = db.find_since(room_id, "2020-06-01 00:00:00", 10).await.unwrap();
        assert_eq!(since.len(), 1);
        assert_eq!(since[0].id, new_msg.id);
    }
}

#[derive(Debug)]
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
