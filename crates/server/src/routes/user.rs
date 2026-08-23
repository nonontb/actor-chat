use crate::handlers::user as user_handler;
use crate::routes::auth::with_auth;
use crate::error::ActorError;
use db::sqlite::Sqlite;
use model::user::{LoginRequest, RegisterRequest, UserEvent, ValidSession};
use std::env;
use tokio::sync::{mpsc, oneshot};
use warp::{Filter, Rejection, Reply};

pub enum UserMessage {
    Register {
        reply_to: oneshot::Sender<Result<UserEvent, ActorError>>,
        user_name: String,
        login: String,
        pwd: String,
    },
    Login {
        reply_to: oneshot::Sender<Result<UserEvent, ActorError>>,
        login: String,
        pwd: String,
    },
    ValidateToken {
        reply_to: oneshot::Sender<Result<ValidSession, ActorError>>,
        token: String,
    },
    Logout {
        reply_to: oneshot::Sender<Result<(), ActorError>>,
        session_id: i64,
    },
}

async fn run_user_actor(mut user_actor: UserActor) {
    while let Some(message) = user_actor.listener.recv().await {
        user_actor.process_user_message(message).await;
    }
}

struct UserActor {
    listener: mpsc::Receiver<UserMessage>,
    db: Sqlite,
}

impl UserActor {
    async fn new(recv: mpsc::Receiver<UserMessage>) -> Result<Self, ActorError> {
        Ok(Self {
            listener: recv,
            db: UserActor::db().await?,
        })
    }

    async fn db() -> Result<Sqlite, ActorError> {
        let db_path = env::var("DATABASE_URL").map_err(ActorError::from)?;
        let db = Sqlite::new(db_path.as_str())
            .await
            .map_err(ActorError::from)?;
        Ok(db)
    }

    async fn process_user_message(&mut self, user_message: UserMessage) {
        match user_message {
            UserMessage::Register {
                reply_to,
                user_name,
                login,
                pwd,
            } => {
                let _ = reply_to
                    .send(user_handler::register(&self.db, user_name, login, pwd).await);
            }
            UserMessage::Login {
                reply_to,
                login,
                pwd,
            } => {
                let _ = reply_to
                    .send(user_handler::login(&self.db, login, pwd).await);
            }
            UserMessage::ValidateToken { reply_to, token } => {
                let _ = reply_to
                    .send(user_handler::validate_token(&self.db, token).await);
            }
            UserMessage::Logout {
                reply_to,
                session_id,
            } => {
                let _ = reply_to
                    .send(user_handler::logout(&self.db, session_id).await);
            }
        }
    }

}

/// Send a message to the UserActor over a one-shot channel and await its
/// reply.  Shared by HTTP handlers and the `with_auth` WebSocket filter.
pub(crate) async fn send_actor_message(
    sender: &mpsc::Sender<UserMessage>,
    build_msg: impl FnOnce(oneshot::Sender<Result<UserEvent, ActorError>>) -> UserMessage,
) -> Result<UserEvent, Rejection> {
    let (tx, rx) = oneshot::channel();
    let msg = build_msg(tx);
    sender
        .send(msg)
        .await
        .map_err(|_| warp::reject::custom(ActorError::ActorDropped))?;
    rx.await
        .map_err(|_| warp::reject::custom(ActorError::ChannelDropped))?
        .map_err(warp::reject::custom)
}

async fn handle_request(
    sender: mpsc::Sender<UserMessage>,
    build_msg: impl FnOnce(oneshot::Sender<Result<UserEvent, ActorError>>) -> UserMessage,
) -> Result<impl Reply, Rejection> {
    let event = send_actor_message(&sender, build_msg).await?;
    Ok(warp::reply::json(&event))
}

pub fn user_route(
    user_handle: UserHandle,
) -> impl Filter<Extract = impl Reply, Error = Rejection> + Clone {
    let UserHandle { sender } = user_handle;
    let sender_for_login = sender.clone();
    let sender_for_register = sender.clone();

    let register = warp::path!("user" / "register")
        .and(warp::post())
        .and(warp::body::json::<RegisterRequest>())
        .and(warp::any().map(move || sender_for_register.clone()))
        .and_then(
            |req: RegisterRequest, sender: mpsc::Sender<UserMessage>| async move {
                handle_request(sender, |tx| UserMessage::Register {
                    reply_to: tx,
                    user_name: req.user_name,
                    login: req.login,
                    pwd: req.pwd,
                })
                .await
            },
        );

    let login = warp::path!("user" / "login")
        .and(warp::post())
        .and(warp::body::json::<LoginRequest>())
        .and(warp::any().map(move || sender_for_login.clone()))
        .and_then(
            |req: LoginRequest, sender: mpsc::Sender<UserMessage>| async move {
                handle_request(sender, |tx| UserMessage::Login {
                    reply_to: tx,
                    login: req.login,
                    pwd: req.pwd,
                })
                .await
            },
        );

    let logout = warp::path!("user" / "logout")
        .and(warp::post())
        .and(with_auth(sender.clone()))
        .and(warp::any().map(move || sender.clone()))
        .and_then(
            |session: ValidSession, sender: mpsc::Sender<UserMessage>| async move {
                let (tx, rx) = oneshot::channel::<Result<(), ActorError>>();
                sender
                    .send(UserMessage::Logout {
                        reply_to: tx,
                        session_id: session.session_id,
                    })
                    .await
                    .map_err(|_| warp::reject::custom(ActorError::ActorDropped))?;
                rx.await
                    .map_err(|_| warp::reject::custom(ActorError::ChannelDropped))?
                    .map_err(warp::reject::custom)?;
                Ok::<_, Rejection>(warp::reply::with_status("", warp::http::StatusCode::OK))
            },
        );

    register.or(login).or(logout)
}

#[derive(Clone)]
pub struct UserHandle {
    pub sender: mpsc::Sender<UserMessage>,
}

impl UserHandle {
    pub async fn new() -> anyhow::Result<Self> {
        let (sender, receiver) = mpsc::channel(8);
        let actor = UserActor::new(receiver).await?;
        tokio::spawn(run_user_actor(actor));

        Ok(Self { sender })
    }

    /// Bypass DATABASE_URL — for tests only.
    #[cfg(test)]
    pub async fn new_with_db(db: Sqlite) -> Self {
        let (sender, receiver) = mpsc::channel(8);
        let actor = UserActor { listener: receiver, db };
        tokio::spawn(run_user_actor(actor));
        Self { sender }
    }
}
