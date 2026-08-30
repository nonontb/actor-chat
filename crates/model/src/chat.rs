use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "type")]
pub enum ClientEvent {
    Join {
        room_name: String,
    },
    Leave {
        room_id: i64,
    },
    Message {
        room_id: i64,
        content: String,
    },
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "type")]
pub enum ChatEvent {
    Message {
        id: i64,
        from: String,
        room_id: i64,
        content: String,
        at: String,
    },
    Joined {
        room_id: i64,
        room_name: String,
    },
    Left {
        room_id: i64,
    },
    Error {
        reason: String,
    },
}
