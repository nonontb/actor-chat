use crate::error::ActorError;

use db::member::RoomMemberRepository;
use db::message::MessageRepository;
use db::room::{Room, RoomRepository};
use db::sqlite::Sqlite;
use model::chat::ChatEvent;
use std::{collections::HashMap, env};
use tokio::sync::{broadcast, mpsc, oneshot};

// ---------------------------------------------------------------------------
// ChatMessage — internal actor mailbox
// ---------------------------------------------------------------------------

pub(crate) enum ChatMessage {
    /// Join a room by name. Creates the room if needed, adds membership,
    /// returns a broadcast receiver + missed messages since last_seen_at.
    Join {
        room_name: String,
        login: String,
        reply_to: oneshot::Sender<Result<JoinResult, ActorError>>,
    },
    /// Permanently leave a room. Deletes it when the last member leaves.
    Leave {
        room_id: i64,
        login: String,
        reply_to: oneshot::Sender<Result<(), ActorError>>,
    },
    /// Re-attach all subscriptions for a returning user without changing membership.
    /// Returns one ReconnectEntry per joined room.
    Reconnect {
        login: String,
        reply_to: oneshot::Sender<Result<Vec<ReconnectEntry>, ActorError>>,
    },
    /// Stamp last_seen_at for all rooms on disconnect (fire-and-forget).
    Disconnect { login: String },
    /// Send a chat message to a room.
    Send {
        login: String,
        room_id: i64,
        content: String,
        reply_to: oneshot::Sender<Result<(), ActorError>>,
    },
    /// Request paginated history.
    History {
        room_id: i64,
        before_id: Option<i64>,
        limit: u32,
        reply_to: oneshot::Sender<Result<ChatEvent, ActorError>>,
    },
    /// List all rooms (discovery).
    ListRooms {
        reply_to: oneshot::Sender<Result<Vec<Room>, ActorError>>,
    },
    /// List rooms the authenticated user is a member of.
    ListMyRooms {
        login: String,
        reply_to: oneshot::Sender<Result<Vec<Room>, ActorError>>,
    },
}

/// Returned to the WS handler after a successful Join.
pub(crate) struct JoinResult {
    pub room_id: i64,
    pub room_name: String,
    pub receiver: broadcast::Receiver<ChatEvent>,
    /// Messages since last_seen_at, capped at 200. Empty for first-ever join.
    pub missed: Vec<ChatEvent>,
}

/// One entry per room returned by Reconnect.
pub(crate) struct ReconnectEntry {
    pub room_id: i64,
    pub room_name: String,
    pub receiver: broadcast::Receiver<ChatEvent>,
    pub missed: Vec<ChatEvent>,
}

// ---------------------------------------------------------------------------
// ChatActor
// ---------------------------------------------------------------------------

struct ChatActor {
    listener: mpsc::Receiver<ChatMessage>,
    db: Sqlite,
    /// Per-room broadcast channel + subscriber count.
    rooms: HashMap<i64, (broadcast::Sender<ChatEvent>, usize)>,
}

impl ChatActor {
    async fn new(recv: mpsc::Receiver<ChatMessage>) -> Result<Self, ActorError> {
        Ok(Self {
            listener: recv,
            db: ChatActor::connect_db().await?,
            rooms: HashMap::new(),
        })
    }

    async fn connect_db() -> Result<Sqlite, ActorError> {
        let db_path = env::var("DATABASE_URL").map_err(ActorError::from)?;
        Sqlite::new(db_path.as_str())
            .await
            .map_err(ActorError::from)
    }

    async fn process(&mut self, msg: ChatMessage) {
        match msg {
            ChatMessage::Join {
                room_name,
                login,
                reply_to,
            } => {
                let _ = reply_to.send(self.join(room_name, login).await);
            }
            ChatMessage::Leave {
                room_id,
                login,
                reply_to,
            } => {
                let _ = reply_to.send(self.leave(room_id, login).await);
            }
            ChatMessage::Reconnect { login, reply_to } => {
                let _ = reply_to.send(self.reconnect(login).await);
            }
            ChatMessage::Disconnect { login } => {
                if let Err(e) = self.db.update_last_seen_all(&login).await {
                    tracing::warn!("disconnect: update_last_seen_all failed for {login}: {e}");
                }
            }
            ChatMessage::Send {
                login,
                room_id,
                content,
                reply_to,
            } => {
                let _ = reply_to.send(self.send_message(login, room_id, content).await);
            }
            ChatMessage::History {
                room_id,
                before_id,
                limit,
                reply_to,
            } => {
                let _ = reply_to.send(self.get_history(room_id, before_id, limit).await);
            }
            ChatMessage::ListRooms { reply_to } => {
                let _ = reply_to.send(self.db.find_all().await.map_err(ActorError::from));
            }
            ChatMessage::ListMyRooms { login, reply_to } => {
                let _ = reply_to.send(
                    self.db
                        .find_rooms_for_user(&login)
                        .await
                        .map_err(ActorError::from),
                );
            }
        }
    }

    // -----------------------------------------------------------------------
    // Join
    // -----------------------------------------------------------------------

    async fn join(&mut self, room_name: String, login: String) -> Result<JoinResult, ActorError> {
        // Find or create the room — the UNIQUE constraint makes this race-safe.
        let room = match self.db.find_by_name(&room_name).await {
            Ok(r) => r,
            Err(_) => self
                .db
                .create_room(&room_name)
                .await
                .map_err(ActorError::from)?,
        };

        // Add membership (INSERT OR IGNORE — idempotent).
        let member = self
            .db
            .add_member(room.id, &login)
            .await
            .map_err(ActorError::from)?;

        // Get-or-create the broadcast channel and increment the counter.
        let (tx, _) = self
            .rooms
            .entry(room.id)
            .or_insert_with(|| (broadcast::channel(64).0, 0));
        let receiver = tx.subscribe();
        // Increment after subscribing so the counter reflects live receivers.
        self.rooms
            .entry(room.id)
            .and_modify(|(_, count)| *count += 1);

        // Fetch messages since last_seen_at, capped at 200.
        let missed = self.messages_since(room.id, &member.last_seen_at).await?;

        Ok(JoinResult {
            room_id: room.id,
            room_name: room.name,
            receiver,
            missed,
        })
    }

    // -----------------------------------------------------------------------
    // Leave
    // -----------------------------------------------------------------------

    async fn leave(&mut self, room_id: i64, login: String) -> Result<(), ActorError> {
        // Stamp last_seen before removing the membership row.
        self.db
            .update_last_seen(room_id, &login)
            .await
            .map_err(ActorError::from)?;

        self.db
            .remove_member(room_id, &login)
            .await
            .map_err(ActorError::from)?;

        // Decrement counter.
        if let Some((_, count)) = self.rooms.get_mut(&room_id) {
            *count = count.saturating_sub(1);
        }

        let remaining = self
            .db
            .count_members(room_id)
            .await
            .map_err(ActorError::from)?;

        if remaining == 0 {
            // Delete room — CASCADE removes room_members + messages.
            self.db
                .delete_room(room_id)
                .await
                .map_err(ActorError::from)?;
            self.rooms.remove(&room_id);
            tracing::info!("room {room_id} deleted — last member left");
        }

        Ok(())
    }

    // -----------------------------------------------------------------------
    // Reconnect
    // -----------------------------------------------------------------------

    async fn reconnect(&mut self, login: String) -> Result<Vec<ReconnectEntry>, ActorError> {
        let rooms = self
            .db
            .find_rooms_for_user(&login)
            .await
            .map_err(ActorError::from)?;

        let mut entries = Vec::with_capacity(rooms.len());

        for room in rooms {
            let last_seen = self
                .db
                .get_last_seen(room.id, &login)
                .await
                .map_err(ActorError::from)?;

            let (tx, _) = self
                .rooms
                .entry(room.id)
                .or_insert_with(|| (broadcast::channel(64).0, 0));
            let receiver = tx.subscribe();
            self.rooms
                .entry(room.id)
                .and_modify(|(_, count)| *count += 1);

            let missed = self.messages_since(room.id, &last_seen).await?;

            entries.push(ReconnectEntry {
                room_id: room.id,
                room_name: room.name,
                receiver,
                missed,
            });
        }

        Ok(entries)
    }

    // -----------------------------------------------------------------------
    // Send
    // -----------------------------------------------------------------------

    async fn send_message(
        &mut self,
        login: String,
        room_id: i64,
        content: String,
    ) -> Result<(), ActorError> {
        let msg = self
            .db
            .create_message(room_id, &login, &content)
            .await
            .map_err(ActorError::from)?;

        let event = ChatEvent::Message {
            id: msg.id,
            from: msg.login,
            room_id: msg.room_id,
            content: msg.content,
            at: msg.created_at,
        };

        if let Some((tx, _)) = self.rooms.get(&room_id) {
            // Lagged receivers are silently dropped by tokio — acceptable here.
            let _ = tx.send(event);
        }

        Ok(())
    }

    // -----------------------------------------------------------------------
    // History
    // -----------------------------------------------------------------------

    async fn get_history(
        &mut self,
        room_id: i64,
        before_id: Option<i64>,
        limit: u32,
    ) -> Result<ChatEvent, ActorError> {
        let rows = match before_id {
            Some(bid) => self
                .db
                .find_before(room_id, bid, limit)
                .await
                .map_err(ActorError::from)?,
            None => self
                .db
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

    // -----------------------------------------------------------------------
    // Helpers
    // -----------------------------------------------------------------------

    /// Fetch messages for `room_id` posted after `since` (exclusive), capped at 200.
    async fn messages_since(
        &self,
        room_id: i64,
        since: &str,
    ) -> Result<Vec<ChatEvent>, ActorError> {
        let rows = self
            .db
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
}

async fn run_chat_actor(mut actor: ChatActor) {
    while let Some(msg) = actor.listener.recv().await {
        actor.process(msg).await;
    }
}

// ---------------------------------------------------------------------------
// ChatHandle — cloneable reference passed to routes
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct ChatHandle {
    pub sender: mpsc::Sender<ChatMessage>,
}

impl ChatHandle {
    pub async fn new() -> anyhow::Result<Self> {
        let (sender, receiver) = mpsc::channel(32);
        let actor = ChatActor::new(receiver).await?;
        tokio::spawn(run_chat_actor(actor));
        Ok(Self { sender })
    }
}
