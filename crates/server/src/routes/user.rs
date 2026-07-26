use crate::routes::auth::with_auth;
use crate::{error::ActorError, password::hash_password, password::verify_password};
use db::{
    session::{Session, SessionRepository},
    sqlite::Sqlite,
    user::{User, UserRepository},
};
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
                let result = self.register(user_name, login, pwd).await;
                let _ = reply_to.send(result.map(|user| UserEvent::Registered {
                    display_name: user.display_name,
                    user_name: user.login,
                }));
            }
            UserMessage::Login {
                reply_to,
                login,
                pwd,
            } => {
                let result = self.login(login, pwd).await;
                let _ = reply_to.send(result.map(|session| UserEvent::Logged {
                    login: session.login,
                    token: session.token,
                }));
            }
            UserMessage::ValidateToken { reply_to, token } => {
                let result = self.validate_token(token).await;
                let _ = reply_to.send(result.map(|session| ValidSession {
                    session_id: session.id,
                    login: session.login,
                    token: session.token,
                }));
            }
            UserMessage::Logout {
                reply_to,
                session_id,
            } => {
                let result = self.logout(session_id).await;
                let _ = reply_to.send(result);
            }
        }
    }

    async fn login(&mut self, login: String, pwd: String) -> Result<Session, ActorError> {
        let user = self
            .db
            .find_by_login(login.as_str())
            .await
            .map_err(ActorError::from)?;

        let is_valid = verify_password(user.password.as_str(), pwd.as_str())
            .map_err(ActorError::from)?;
        if is_valid {
            self.db
                .create_session(login.as_str())
                .await
                .map_err(ActorError::from)
        } else {
            Err(ActorError::InvalidCredentials)
        }
    }

    async fn logout(&mut self, session_id: i64) -> Result<(), ActorError> {
        self.db
            .delete_session(session_id)
            .await
            .map(|_| ())
            .map_err(ActorError::from)
    }

    async fn validate_token(&mut self, token: String) -> Result<Session, ActorError> {
        self.db
            .has_active_session(token.as_str())
            .await
            .map_err(ActorError::from)?
            .ok_or(ActorError::NotAuthorized(token))
    }

    async fn register(
        &mut self,
        display_name: String,
        login: String,
        pwd: String,
    ) -> Result<User, ActorError> {
        let hashed_pwd = hash_password(pwd.as_str()).map_err(ActorError::from)?;
        let display_name = if display_name.is_empty() {
            login.clone()
        } else {
            display_name
        };
        let new_user = self
            .db
            .create_user(display_name.as_str(), login.as_str(), hashed_pwd.as_str())
            .await
            .map_err(ActorError::from)?;

        Ok(new_user)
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
}
