use crate::error::DBError;
use crate::room::Room;
use crate::sqlite::Sqlite;
use async_trait::async_trait;

pub struct RoomMember {
    pub room_id: i64,
    pub login: String,
    pub joined_at: String,
    pub last_seen_at: String,
}

#[async_trait]
pub trait RoomMemberRepository {
    /// Insert a membership row. No-op if the user is already a member.
    async fn add_member(&self, room_id: i64, login: &str) -> Result<RoomMember, DBError>;

    /// Remove a membership row. Returns the number of rows affected.
    async fn remove_member(&self, room_id: i64, login: &str) -> Result<u64, DBError>;

    /// Count active members in a room.
    async fn count_members(&self, room_id: i64) -> Result<i64, DBError>;

    /// All rooms a user is currently a member of.
    async fn find_rooms_for_user(&self, login: &str) -> Result<Vec<Room>, DBError>;

    /// Stamp last_seen_at = now for one (room, user) pair.
    async fn update_last_seen(&self, room_id: i64, login: &str) -> Result<(), DBError>;

    /// Stamp last_seen_at = now for all rooms a user is a member of.
    async fn update_last_seen_all(&self, login: &str) -> Result<(), DBError>;

    /// Retrieve last_seen_at for a (room, user) pair.
    async fn get_last_seen(&self, room_id: i64, login: &str) -> Result<String, DBError>;
}

#[async_trait]
impl RoomMemberRepository for Sqlite {
    async fn add_member(&self, room_id: i64, login: &str) -> Result<RoomMember, DBError> {
        // INSERT OR IGNORE so concurrent joins on the same room are idempotent.
        sqlx::query!(
            "INSERT OR IGNORE INTO room_members (room_id, login) VALUES (?, ?)",
            room_id,
            login,
        )
        .execute(&self.pool)
        .await?;

        // Fetch the row regardless of whether it was just inserted or already existed.
        sqlx::query_as!(
            RoomMember,
            "SELECT room_id as 'room_id!', login, joined_at, last_seen_at
             FROM room_members WHERE room_id = ? AND login = ?",
            room_id,
            login,
        )
        .fetch_optional(&self.pool)
        .await?
        .ok_or(DBError::NoRecord {
            field: "room_id+login".into(),
            value: format!("{room_id}+{login}"),
        })
    }

    async fn remove_member(&self, room_id: i64, login: &str) -> Result<u64, DBError> {
        let res = sqlx::query!(
            "DELETE FROM room_members WHERE room_id = ? AND login = ?",
            room_id,
            login,
        )
        .execute(&self.pool)
        .await?;

        Ok(res.rows_affected())
    }

    async fn count_members(&self, room_id: i64) -> Result<i64, DBError> {
        let row = sqlx::query!(
            "SELECT COUNT(*) as count FROM room_members WHERE room_id = ?",
            room_id,
        )
        .fetch_one(&self.pool)
        .await?;

        Ok(row.count)
    }

    async fn find_rooms_for_user(&self, login: &str) -> Result<Vec<Room>, DBError> {
        let rooms = sqlx::query_as!(
            Room,
            "SELECT r.id as 'id!', r.name, r.created_at
             FROM rooms r
             INNER JOIN room_members m ON m.room_id = r.id
             WHERE m.login = ?",
            login,
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rooms)
    }

    async fn update_last_seen(&self, room_id: i64, login: &str) -> Result<(), DBError> {
        sqlx::query!(
            "UPDATE room_members SET last_seen_at = CURRENT_TIMESTAMP
             WHERE room_id = ? AND login = ?",
            room_id,
            login,
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    async fn update_last_seen_all(&self, login: &str) -> Result<(), DBError> {
        sqlx::query!(
            "UPDATE room_members SET last_seen_at = CURRENT_TIMESTAMP WHERE login = ?",
            login,
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    async fn get_last_seen(&self, room_id: i64, login: &str) -> Result<String, DBError> {
        let row = sqlx::query!(
            "SELECT last_seen_at FROM room_members WHERE room_id = ? AND login = ?",
            room_id,
            login,
        )
        .fetch_optional(&self.pool)
        .await?
        .ok_or(DBError::NoRecord {
            field: "room_id+login".into(),
            value: format!("{room_id}+{login}"),
        })?;

        Ok(row.last_seen_at)
    }
}
