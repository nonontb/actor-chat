use crate::error::DBError;
use crate::sqlite::Sqlite;
use async_trait::async_trait;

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
            value: format!("{name}"),
        })
    }
}
