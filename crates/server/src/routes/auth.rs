use crate::error::ActorError;
use crate::routes::user::UserMessage;
use model::user::ValidSession;
use tokio::sync::{mpsc, oneshot};
use warp::{Filter, Rejection};

/// Warp filter that validates a session token from the `Authorization` header.
///
/// Expects: `Authorization: Bearer <token>`
/// Extracts [`ValidSession`] on success, rejects with `NotAuthorized` otherwise.
///
/// # Usage
///
/// ```ignore
/// .and(with_auth(sender))
/// .and_then(|..., session: ValidSession, ...| async { ... })
/// ```
pub fn with_auth(
    sender: mpsc::Sender<UserMessage>,
) -> impl Filter<Extract = (ValidSession,), Error = Rejection> + Clone {
    warp::any()
        .and(warp::header::optional::<String>("authorization"))
        .and(warp::any().map(move || sender.clone()))
        .and_then(
            |auth: Option<String>, sender: mpsc::Sender<UserMessage>| async move {
                let token = auth
                    .and_then(|v| v.strip_prefix("Bearer ").map(|s| s.to_owned()))
                    .ok_or_else(|| {
                        warp::reject::custom(ActorError::NotAuthorized(
                            "missing or malformed Authorization header".into(),
                        ))
                    })?;

                let (tx, rx) = oneshot::channel::<Result<ValidSession, ActorError>>();

                sender
                    .send(UserMessage::ValidateToken {
                        reply_to: tx,
                        token,
                    })
                    .await
                    .map_err(|_| warp::reject::custom(ActorError::ActorDropped))?;

                rx.await
                    .map_err(|_| warp::reject::custom(ActorError::ChannelDropped))?
                    .map_err(warp::reject::custom)
            },
        )
}
