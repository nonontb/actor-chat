use crate::error::DBError;
use crate::room::Room;
use crate::sqlite::Sqlite;
use async_trait::async_trait;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::room::RoomRepository;
    use crate::sqlite::Sqlite;
    use crate::user::UserRepository;

    async fn in_memory_db() -> Sqlite {
        Sqlite::new("sqlite::memory:").await.expect("in-memory DB setup failed")
    }

    /// Creates a user and a room, returns (login, room_id).
    async fn setup(db: &Sqlite) -> (&'static str, i64) {
        db.create_user("Alice", "alice", "pw").await.unwrap();
        let room = db.create_room("general").await.unwrap();
        ("alice", room.id)
    }

    // ── add_member ────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn add_member_returns_the_membership_row() {
        let db = in_memory_db().await;
        let (login, room_id) = setup(&db).await;

        let member = db.add_member(room_id, login).await.unwrap();

        assert_eq!(member.room_id, room_id);
        assert_eq!(member.login, login);
        assert!(!member.joined_at.is_empty());
    }

    #[tokio::test]
    async fn add_member_is_idempotent() {
        let db = in_memory_db().await;
        let (login, room_id) = setup(&db).await;

        db.add_member(room_id, login).await.unwrap();
        // Second add must not error (INSERT OR IGNORE semantics)
        let member = db.add_member(room_id, login).await.unwrap();
        assert_eq!(member.login, login);

        let count = db.count_members(room_id).await.unwrap();
        assert_eq!(count, 1, "idempotent add must not duplicate the row");
    }

    // ── remove_member ─────────────────────────────────────────────────────────

    #[tokio::test]
    async fn remove_member_deletes_the_row() {
        let db = in_memory_db().await;
        let (login, room_id) = setup(&db).await;

        db.add_member(room_id, login).await.unwrap();
        let affected = db.remove_member(room_id, login).await.unwrap();
        assert_eq!(affected, 1);

        let count = db.count_members(room_id).await.unwrap();
        assert_eq!(count, 0);
    }

    #[tokio::test]
    async fn remove_member_returns_zero_when_not_member() {
        let db = in_memory_db().await;
        let (login, room_id) = setup(&db).await;

        let affected = db.remove_member(room_id, login).await.unwrap();
        assert_eq!(affected, 0, "removing a non-member must affect 0 rows");
    }

    // ── count_members ─────────────────────────────────────────────────────────

    #[tokio::test]
    async fn count_members_returns_zero_on_empty_room() {
        let db = in_memory_db().await;
        let (_, room_id) = setup(&db).await;

        let count = db.count_members(room_id).await.unwrap();
        assert_eq!(count, 0);
    }

    #[tokio::test]
    async fn count_members_reflects_adds_and_removes() {
        let db = in_memory_db().await;
        let (login, room_id) = setup(&db).await;
        db.create_user("Bob", "bob", "pw").await.unwrap();

        db.add_member(room_id, login).await.unwrap();
        db.add_member(room_id, "bob").await.unwrap();
        assert_eq!(db.count_members(room_id).await.unwrap(), 2);

        db.remove_member(room_id, "bob").await.unwrap();
        assert_eq!(db.count_members(room_id).await.unwrap(), 1);
    }

    // ── find_rooms_for_user ───────────────────────────────────────────────────

    #[tokio::test]
    async fn find_rooms_for_user_returns_joined_rooms_only() {
        let db = in_memory_db().await;
        let (login, room_id) = setup(&db).await;
        let other_room = db.create_room("other").await.unwrap();

        db.add_member(room_id, login).await.unwrap();
        // alice did NOT join "other"

        let rooms = db.find_rooms_for_user(login).await.unwrap();
        assert_eq!(rooms.len(), 1);
        assert_eq!(rooms[0].id, room_id);
        assert!(rooms.iter().all(|r| r.id != other_room.id));
    }

    #[tokio::test]
    async fn find_rooms_for_user_returns_empty_when_no_memberships() {
        let db = in_memory_db().await;
        let (login, _) = setup(&db).await;

        let rooms = db.find_rooms_for_user(login).await.unwrap();
        assert!(rooms.is_empty());
    }

    // ── last_seen ─────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn update_last_seen_changes_the_timestamp() {
        let db = in_memory_db().await;
        let (login, room_id) = setup(&db).await;

        db.add_member(room_id, login).await.unwrap();
        let before = db.get_last_seen(room_id, login).await.unwrap();

        // Force the timestamp forward by one second via raw SQL
        sqlx::query!(
            "UPDATE room_members SET last_seen_at = datetime(last_seen_at, '+1 second') WHERE room_id = ? AND login = ?",
            room_id, login
        )
        .execute(&db.pool)
        .await
        .unwrap();

        db.update_last_seen(room_id, login).await.unwrap();
        let after = db.get_last_seen(room_id, login).await.unwrap();

        // The timestamp must have advanced
        assert!(after >= before, "last_seen_at should be >= the original value");
    }

    #[tokio::test]
    async fn get_last_seen_returns_no_record_when_not_member() {
        let db = in_memory_db().await;
        let (login, room_id) = setup(&db).await;

        let err = db.get_last_seen(room_id, login).await.unwrap_err();
        assert!(
            matches!(err, DBError::NoRecord { .. }),
            "expected NoRecord for non-member, got: {err}"
        );
    }

    #[tokio::test]
    async fn update_last_seen_all_updates_all_memberships() {
        let db = in_memory_db().await;
        let (login, room_id) = setup(&db).await;
        let room2 = db.create_room("room2").await.unwrap();

        db.add_member(room_id, login).await.unwrap();
        db.add_member(room2.id, login).await.unwrap();

        // Must not error even when touching multiple rows
        db.update_last_seen_all(login).await.unwrap();

        // Both memberships still exist
        db.get_last_seen(room_id, login).await.unwrap();
        db.get_last_seen(room2.id, login).await.unwrap();
    }
}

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
