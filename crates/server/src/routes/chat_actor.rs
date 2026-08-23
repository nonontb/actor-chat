use crate::error::ActorError;
use crate::handlers::chat as chat_handler;

use db::member::RoomMemberRepository;
use db::room::Room;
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
                let _ = reply_to.send(chat_handler::list_rooms(&self.db).await);
            }
            ChatMessage::ListMyRooms { login, reply_to } => {
                let _ = reply_to.send(chat_handler::list_my_rooms(&self.db, &login).await);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Join — delegate logic, manage broadcast map here
    // -----------------------------------------------------------------------

    async fn join(&mut self, room_name: String, login: String) -> Result<JoinResult, ActorError> {
        let out = chat_handler::join(&self.db, room_name, &login).await?;

        let (tx, _) = self
            .rooms
            .entry(out.room_id)
            .or_insert_with(|| (broadcast::channel(64).0, 0));
        let receiver = tx.subscribe();
        self.rooms
            .entry(out.room_id)
            .and_modify(|(_, count)| *count += 1);

        Ok(JoinResult {
            room_id: out.room_id,
            room_name: out.room_name,
            receiver,
            missed: out.missed,
        })
    }

    // -----------------------------------------------------------------------
    // Leave — delegate logic, clean up broadcast map here
    // -----------------------------------------------------------------------

    async fn leave(&mut self, room_id: i64, login: String) -> Result<(), ActorError> {
        if let Some((_, count)) = self.rooms.get_mut(&room_id) {
            *count = count.saturating_sub(1);
        }

        let room_deleted = chat_handler::leave(&self.db, room_id, &login).await?;

        if room_deleted {
            self.rooms.remove(&room_id);
            tracing::info!("room {room_id} deleted — last member left");
        }

        Ok(())
    }

    // -----------------------------------------------------------------------
    // Reconnect — delegate logic, manage broadcast map here
    // -----------------------------------------------------------------------

    async fn reconnect(&mut self, login: String) -> Result<Vec<ReconnectEntry>, ActorError> {
        let outputs = chat_handler::reconnect(&self.db, &login).await?;

        let entries = outputs
            .into_iter()
            .map(|out| {
                let (tx, _) = self
                    .rooms
                    .entry(out.room_id)
                    .or_insert_with(|| (broadcast::channel(64).0, 0));
                let receiver = tx.subscribe();
                self.rooms
                    .entry(out.room_id)
                    .and_modify(|(_, count)| *count += 1);

                ReconnectEntry {
                    room_id: out.room_id,
                    room_name: out.room_name,
                    receiver,
                    missed: out.missed,
                }
            })
            .collect();

        Ok(entries)
    }

    // -----------------------------------------------------------------------
    // Send — delegate logic, broadcast event here
    // -----------------------------------------------------------------------

    async fn send_message(
        &mut self,
        login: String,
        room_id: i64,
        content: String,
    ) -> Result<(), ActorError> {
        let event = chat_handler::send_message(&self.db, &login, room_id, content).await?;

        if let Some((tx, _)) = self.rooms.get(&room_id) {
            let _ = tx.send(event);
        }

        Ok(())
    }

    // -----------------------------------------------------------------------
    // History — pure delegation
    // -----------------------------------------------------------------------

    async fn get_history(
        &mut self,
        room_id: i64,
        before_id: Option<i64>,
        limit: u32,
    ) -> Result<ChatEvent, ActorError> {
        chat_handler::get_history(&self.db, room_id, before_id, limit).await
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

    /// Bypass DATABASE_URL — for tests only.
    #[cfg(test)]
    pub async fn new_with_db(db: Sqlite) -> Self {
        let (sender, receiver) = mpsc::channel(32);
        let actor = ChatActor { listener: receiver, db, rooms: std::collections::HashMap::new() };
        tokio::spawn(run_chat_actor(actor));
        Self { sender }
    }
}
