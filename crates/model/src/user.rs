use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
pub struct RegisterRequest {
    pub user_name: String,
    pub login: String,
    pub pwd: String,
}

#[derive(Deserialize)]
pub struct LoginRequest {
    pub login: String,
    pub pwd: String,
}

#[derive(Debug, Clone)]
pub struct ValidSession {
    pub session_id: i64,
    pub token: String,
    pub login: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "type")]
pub enum UserEvent {
    Logged {
        login: String,
        token: String,
    },
    Registered {
        display_name: String,
        user_name: String,
    },
}
