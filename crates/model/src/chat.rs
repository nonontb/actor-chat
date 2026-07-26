use serde::{Deserialize, Serialize};

/// Messages sent from the client to the server over WebSocket.
#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "type")]
pub enum ClientEvent {
    /// Join a room by name. Creates the room if it does not exist yet.
    Join {
        room_name: String,
    },
    /// Permanently leave a room. Deletes the room if this is the last member.
    Leave {
        room_id: i64,
    },
    /// Send a message to a room the user has joined.
    Message {
        room_id: i64,
        content: String,
    },
    /// Request paginated history for a room.
    History {
        room_id: i64,
        before_id: Option<i64>,
        limit: u32,
    },
}

/// Messages sent from the server to the client over WebSocket.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "type")]
pub enum ChatEvent {
    /// A message was posted to a room.
    Message {
        id: i64,
        from: String,
        room_id: i64,
        content: String,
        at: String,
    },
    /// Acknowledgement: user successfully joined a room.
    Joined {
        room_id: i64,
        room_name: String,
    },
    /// Acknowledgement: user successfully left a room.
    Left {
        room_id: i64,
    },
    /// History page for a room (response to History request or sent on join/reconnect).
    History {
        room_id: i64,
        messages: Vec<ChatEvent>,
    },
    /// Server-side error scoped to a specific request.
    Error {
        reason: String,
    },
}
