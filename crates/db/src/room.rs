use crate::error::DBError;
use crate::sqlite::Sqlite;
use async_trait::async_trait;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sqlite::Sqlite;

    async fn in_memory_db() -> Sqlite {
        Sqlite::new("sqlite::memory:").await.expect("in-memory DB setup failed")
    }

    // ── create ────────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn create_room_returns_the_inserted_row() {
        let db = in_memory_db().await;
        let room = db.create_room("general").await.unwrap();

        assert!(room.id > 0);
        assert_eq!(room.name, "general");
        assert!(!room.created_at.is_empty());
    }

    #[tokio::test]
    async fn create_room_duplicate_name_returns_already_exists() {
        let db = in_memory_db().await;
        db.create_room("general").await.unwrap();

        let err = db.create_room("general").await.unwrap_err();
        assert!(
            matches!(err, DBError::AlreadyExists(_)),
            "expected AlreadyExists, got: {err}"
        );
    }

    // ── find_by_name ──────────────────────────────────────────────────────────

    #[tokio::test]
    async fn find_by_name_returns_the_correct_room() {
        let db = in_memory_db().await;
        db.create_room("lobby").await.unwrap();

        let found = db.find_by_name("lobby").await.unwrap();
        assert_eq!(found.name, "lobby");
        assert!(found.id > 0);
    }

    #[tokio::test]
    async fn find_by_name_returns_no_record_when_unknown() {
        let db = in_memory_db().await;

        let err = db.find_by_name("nonexistent").await.unwrap_err();
        assert!(
            matches!(err, DBError::NoRecord { .. }),
            "expected NoRecord, got: {err}"
        );
    }

    // ── find_all ──────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn find_all_returns_empty_vec_on_empty_db() {
        let db = in_memory_db().await;

        let rooms = db.find_all().await.unwrap();
        assert!(rooms.is_empty(), "expected empty vec, got {} rooms", rooms.len());
    }

    #[tokio::test]
    async fn find_all_returns_all_inserted_rooms() {
        let db = in_memory_db().await;
        db.create_room("alpha").await.unwrap();
        db.create_room("beta").await.unwrap();
        db.create_room("gamma").await.unwrap();

        let rooms = db.find_all().await.unwrap();
        assert_eq!(rooms.len(), 3);
        let names: Vec<&str> = rooms.iter().map(|r| r.name.as_str()).collect();
        assert!(names.contains(&"alpha"));
        assert!(names.contains(&"beta"));
        assert!(names.contains(&"gamma"));
    }

    // ── delete ────────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn delete_room_removes_the_row() {
        let db = in_memory_db().await;
        let room = db.create_room("to-delete").await.unwrap();

        db.delete_room(room.id).await.unwrap();

        let err = db.find_by_name("to-delete").await.unwrap_err();
        assert!(matches!(err, DBError::NoRecord { .. }));
    }

    #[tokio::test]
    async fn delete_room_nonexistent_is_silent() {
        let db = in_memory_db().await;
        // Deleting a non-existent room must not return an error
        db.delete_room(9999).await.unwrap();
    }
}

#[derive(Debug)]
pub struct Room {
    pub id: i64,
    pub name: String,
    pub created_at: String,
}

#[async_trait]
pub trait RoomRepository {
    async fn create_room(&self, name: &str) -> Result<Room, DBError>;
    async fn find_by_name(&self, name: &str) -> Result<Room, DBError>;
    async fn find_all(&self) -> Result<Vec<Room>, DBError>;
    async fn delete_room(&self, room_id: i64) -> Result<(), DBError>;
}

#[async_trait]
impl RoomRepository for Sqlite {
    async fn create_room(&self, name: &str) -> Result<Room, DBError> {
        sqlx::query_as!(
            Room,
            "INSERT INTO rooms (name) VALUES (?) RETURNING id as 'id!', name, created_at",
            name
        )
        .fetch_one(&self.pool)
        .await
        .map_err(|e| match e {
            sqlx::Error::Database(ref db_err) if db_err.is_unique_violation() => {
                DBError::AlreadyExists(name.to_string())
            }
            _ => DBError::DatabaseError(e),
        })
    }

    async fn find_all(&self) -> Result<Vec<Room>, DBError> {
        let rooms = sqlx::query_as!(Room, "SELECT id as 'id!', name, created_at FROM rooms")
            .fetch_all(&self.pool)
            .await?;

        Ok(rooms)
    }

    async fn delete_room(&self, room_id: i64) -> Result<(), DBError> {
        // CASCADE handles room_members and messages automatically.
        sqlx::query!("DELETE FROM rooms WHERE id = ?", room_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn find_by_name(&self, name: &str) -> Result<Room, DBError> {
        sqlx::query_as!(
            Room,
            "SELECT id as 'id!', name, created_at FROM rooms WHERE name = ?",
            name
        )
        .fetch_optional(&self.pool)
        .await?
        .ok_or(DBError::NoRecord {
            field: String::from("name"),
            value: name.to_string(),
        })
    }
}
