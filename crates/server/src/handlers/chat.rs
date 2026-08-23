use crate::error::ActorError;
use db::member::RoomMemberRepository;
use db::message::MessageRepository;
use db::room::{Room, RoomRepository};
use model::chat::ChatEvent;

pub struct JoinOutput {
    pub room_id: i64,
    pub room_name: String,
    pub missed: Vec<ChatEvent>,
}

pub struct ReconnectRoomOutput {
    pub room_id: i64,
    pub room_name: String,
    pub missed: Vec<ChatEvent>,
}

/*
 Find-or-create the room, add membership, return room info + missed messages.
 The caller is responsible for managing the broadcast channel map.
 */
pub async fn join(
    db: &(impl RoomRepository + RoomMemberRepository + MessageRepository + Sync),
    room_name: String,
    login: &str,
) -> Result<JoinOutput, ActorError> {
    let room = match db.find_by_name(&room_name).await {
        Ok(r) => r,
        Err(_) => db.create_room(&room_name).await.map_err(ActorError::from)?,
    };

    let member = db
        .add_member(room.id, login)
        .await
        .map_err(ActorError::from)?;

    let missed = messages_since(db, room.id, &member.last_seen_at).await?;

    Ok(JoinOutput {
        room_id: room.id,
        room_name: room.name,
        missed,
    })
}

// Remove membership, optionally delete the room when it becomes empty.
pub async fn leave(
    db: &(impl RoomRepository + RoomMemberRepository + Sync),
    room_id: i64,
    login: &str,
) -> Result<bool, ActorError> {
    db.update_last_seen(room_id, login)
        .await
        .map_err(ActorError::from)?;
    db.remove_member(room_id, login)
        .await
        .map_err(ActorError::from)?;

    let remaining = db.count_members(room_id).await.map_err(ActorError::from)?;

    if remaining == 0 {
        db.delete_room(room_id).await.map_err(ActorError::from)?;
        return Ok(true); // room was deleted
    }
    Ok(false)
}

// Fetch all rooms the user is a member of, plus missed messages per room.
pub async fn reconnect(
    db: &(impl RoomRepository + RoomMemberRepository + MessageRepository + Sync),
    login: &str,
) -> Result<Vec<ReconnectRoomOutput>, ActorError> {
    let rooms = db
        .find_rooms_for_user(login)
        .await
        .map_err(ActorError::from)?;

    let mut entries = Vec::with_capacity(rooms.len());
    for room in rooms {
        let last_seen = db
            .get_last_seen(room.id, login)
            .await
            .map_err(ActorError::from)?;
        let missed = messages_since(db, room.id, &last_seen).await?;
        entries.push(ReconnectRoomOutput {
            room_id: room.id,
            room_name: room.name,
            missed,
        });
    }
    Ok(entries)
}

// Persist a message and build the broadcast event. Broadcasting is the caller's job.
pub async fn send_message(
    db: &(impl MessageRepository + Sync),
    login: &str,
    room_id: i64,
    content: String,
) -> Result<ChatEvent, ActorError> {
    let msg = db
        .create_message(room_id, login, &content)
        .await
        .map_err(ActorError::from)?;

    Ok(ChatEvent::Message {
        id: msg.id,
        from: msg.login,
        room_id: msg.room_id,
        content: msg.content,
        at: msg.created_at,
    })
}

/// Fetch paginated history for a room.
pub async fn get_history(
    db: &(impl MessageRepository + Sync),
    room_id: i64,
    before_id: Option<i64>,
    limit: u32,
) -> Result<ChatEvent, ActorError> {
    let rows = match before_id {
        Some(bid) => db
            .find_before(room_id, bid, limit)
            .await
            .map_err(ActorError::from)?,
        None => db
            .find_by_room(room_id, limit)
            .await
            .map_err(ActorError::from)?,
    };

    Ok(ChatEvent::History {
        room_id,
        messages: rows
            .into_iter()
            .map(|m| ChatEvent::Message {
                id: m.id,
                from: m.login,
                room_id: m.room_id,
                content: m.content,
                at: m.created_at,
            })
            .collect(),
    })
}

/// List all rooms.
pub async fn list_rooms(db: &(impl RoomRepository + Sync)) -> Result<Vec<Room>, ActorError> {
    db.find_all().await.map_err(ActorError::from)
}

/// List rooms for a specific user.
pub async fn list_my_rooms(
    db: &(impl RoomMemberRepository + Sync),
    login: &str,
) -> Result<Vec<Room>, ActorError> {
    db.find_rooms_for_user(login)
        .await
        .map_err(ActorError::from)
}

// ---------------------------------------------------------------------------
// Internal helper
// ---------------------------------------------------------------------------

async fn messages_since(
    db: &(impl MessageRepository + Sync),
    room_id: i64,
    since: &str,
) -> Result<Vec<ChatEvent>, ActorError> {
    let rows = db
        .find_since(room_id, since, 200)
        .await
        .map_err(ActorError::from)?;

    Ok(rows
        .into_iter()
        .map(|m| ChatEvent::Message {
            id: m.id,
            from: m.login,
            room_id: m.room_id,
            content: m.content,
            at: m.created_at,
        })
        .collect())
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use db::sqlite::Sqlite;
    use db::user::UserRepository;
    use model::chat::ChatEvent;

    async fn db() -> Sqlite {
        Sqlite::new("sqlite::memory:")
            .await
            .expect("in-memory DB setup failed")
    }

    /// Seed a user + room, return (login, room_id).
    async fn setup(db: &Sqlite) -> (&'static str, i64) {
        db.create_user("Alice", "alice", "pw").await.unwrap();
        let room = db.create_room("general").await.unwrap();
        ("alice", room.id)
    }

    // ── join ─────────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn join_creates_room_when_it_does_not_exist() {
        let db = db().await;
        db.create_user("Alice", "alice", "pw").await.unwrap();

        let out = join(&db, "new-room".into(), "alice").await.unwrap();
        assert_eq!(out.room_name, "new-room");
        assert!(out.room_id > 0);
    }

    #[tokio::test]
    async fn join_finds_existing_room() {
        let db = db().await;
        let (login, room_id) = setup(&db).await;

        let out = join(&db, "general".into(), login).await.unwrap();
        assert_eq!(out.room_id, room_id);
    }

    #[tokio::test]
    async fn join_is_idempotent_for_same_user() {
        let db = db().await;
        let (login, _) = setup(&db).await;

        join(&db, "general".into(), login).await.unwrap();
        // Second join must not error
        join(&db, "general".into(), login).await.unwrap();
    }

    #[tokio::test]
    async fn join_missed_is_empty_on_first_join() {
        let db = db().await;
        db.create_user("Alice", "alice", "pw").await.unwrap();

        let out = join(&db, "general".into(), "alice").await.unwrap();
        assert!(out.missed.is_empty());
    }

    // ── leave ─────────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn leave_returns_false_when_other_members_remain() {
        let db = db().await;
        let (login, room_id) = setup(&db).await;
        db.create_user("Bob", "bob", "pw").await.unwrap();

        join(&db, "general".into(), login).await.unwrap();
        join(&db, "general".into(), "bob").await.unwrap();

        let deleted = leave(&db, room_id, login).await.unwrap();
        assert!(!deleted);
    }

    #[tokio::test]
    async fn leave_returns_true_and_deletes_room_when_last_member_leaves() {
        let db = db().await;
        let (login, room_id) = setup(&db).await;
        join(&db, "general".into(), login).await.unwrap();

        let deleted = leave(&db, room_id, login).await.unwrap();
        assert!(deleted, "room should be deleted when last member leaves");
    }

    // ── send_message ──────────────────────────────────────────────────────────

    #[tokio::test]
    async fn send_message_returns_message_event() {
        let db = db().await;
        let (login, room_id) = setup(&db).await;

        let event = send_message(&db, login, room_id, "hello".into())
            .await
            .unwrap();

        assert!(matches!(event, ChatEvent::Message { .. }));
        if let ChatEvent::Message {
            from,
            room_id: rid,
            content,
            ..
        } = event
        {
            assert_eq!(from, login);
            assert_eq!(rid, room_id);
            assert_eq!(content, "hello");
        }
    }

    // ── get_history ───────────────────────────────────────────────────────────

    #[tokio::test]
    async fn get_history_without_cursor_returns_recent_messages() {
        let db = db().await;
        let (login, room_id) = setup(&db).await;

        send_message(&db, login, room_id, "msg1".into())
            .await
            .unwrap();
        send_message(&db, login, room_id, "msg2".into())
            .await
            .unwrap();

        let event = get_history(&db, room_id, None, 10).await.unwrap();
        assert!(matches!(event, ChatEvent::History { .. }));
        if let ChatEvent::History { messages, .. } = event {
            assert_eq!(messages.len(), 2);
        }
    }

    #[tokio::test]
    async fn get_history_with_cursor_returns_only_older_messages() {
        let db = db().await;
        let (login, room_id) = setup(&db).await;

        send_message(&db, login, room_id, "oldest".into())
            .await
            .unwrap();
        let pivot = if let ChatEvent::Message { id, .. } =
            send_message(&db, login, room_id, "pivot".into())
                .await
                .unwrap()
        {
            id
        } else {
            panic!("expected Message event")
        };
        send_message(&db, login, room_id, "newest".into())
            .await
            .unwrap();

        let event = get_history(&db, room_id, Some(pivot), 10).await.unwrap();
        if let ChatEvent::History { messages, .. } = event {
            assert_eq!(messages.len(), 1);
            if let ChatEvent::Message { content, .. } = &messages[0] {
                assert_eq!(content, "oldest");
            }
        }
    }

    #[tokio::test]
    async fn get_history_returns_empty_for_room_with_no_messages() {
        let db = db().await;
        let (_, room_id) = setup(&db).await;

        let event = get_history(&db, room_id, None, 10).await.unwrap();
        if let ChatEvent::History { messages, .. } = event {
            assert!(messages.is_empty());
        }
    }

    // ── list_rooms ────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn list_rooms_returns_all_rooms() {
        let db = db().await;
        db.create_room("alpha").await.unwrap();
        db.create_room("beta").await.unwrap();

        let rooms = list_rooms(&db).await.unwrap();
        assert_eq!(rooms.len(), 2);
    }

    #[tokio::test]
    async fn list_rooms_returns_empty_on_empty_db() {
        let db = db().await;
        let rooms = list_rooms(&db).await.unwrap();
        assert!(rooms.is_empty());
    }

    // ── list_my_rooms ─────────────────────────────────────────────────────────

    #[tokio::test]
    async fn list_my_rooms_returns_only_joined_rooms() {
        let db = db().await;
        let (login, room_id) = setup(&db).await;
        db.create_room("other").await.unwrap();

        join(&db, "general".into(), login).await.unwrap();

        let rooms = list_my_rooms(&db, login).await.unwrap();
        assert_eq!(rooms.len(), 1);
        assert_eq!(rooms[0].id, room_id);
    }

    // ── reconnect ─────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn reconnect_returns_all_joined_rooms() {
        let db = db().await;
        let (login, _) = setup(&db).await;
        db.create_room("room2").await.unwrap();

        join(&db, "general".into(), login).await.unwrap();
        join(&db, "room2".into(), login).await.unwrap();

        let entries = reconnect(&db, login).await.unwrap();
        assert_eq!(entries.len(), 2);
    }

    #[tokio::test]
    async fn reconnect_returns_empty_when_no_memberships() {
        let db = db().await;
        db.create_user("Alice", "alice", "pw").await.unwrap();

        let entries = reconnect(&db, "alice").await.unwrap();
        assert!(entries.is_empty());
    }
}
