use super::chat_actor::{ChatHandle, ChatMessage};
use crate::error::ActorError;
use crate::routes::auth::with_auth;
use crate::routes::user::UserHandle;

use db::room::Room;
use model::user::ValidSession;
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;
use warp::{Filter, Rejection, Reply};

// ---------------------------------------------------------------------------
// DTOs
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct CreateRoomRequest {
    name: String,
}

#[derive(Serialize)]
struct RoomResponse {
    id: i64,
    name: String,
    created_at: String,
}

impl From<Room> for RoomResponse {
    fn from(r: Room) -> Self {
        Self {
            id: r.id,
            name: r.name,
            created_at: r.created_at,
        }
    }
}

// ---------------------------------------------------------------------------
// Route
// ---------------------------------------------------------------------------

pub fn room_route(
    user_handle: UserHandle,
    chat_handle: ChatHandle,
) -> impl Filter<Extract = impl Reply, Error = Rejection> + Clone {
    let sender = user_handle.sender;

    // GET /rooms — all rooms (discovery)
    let list_all = {
        let chat_handle = chat_handle.clone();
        let sender = sender.clone();
        warp::path!("rooms")
            .and(warp::get())
            .and(with_auth(sender))
            .and(warp::any().map(move || chat_handle.clone()))
            .and_then(
                |_session: ValidSession, chat_handle: ChatHandle| async move {
                    let (tx, rx) = oneshot::channel();
                    chat_handle
                        .sender
                        .send(ChatMessage::ListRooms { reply_to: tx })
                        .await
                        .map_err(|_| warp::reject::custom(ActorError::ActorDropped))?;

                    rx.await
                        .map_err(|_| warp::reject::custom(ActorError::ChannelDropped))?
                        .map(|rooms| {
                            let body: Vec<RoomResponse> =
                                rooms.into_iter().map(RoomResponse::from).collect();
                            warp::reply::json(&body)
                        })
                        .map_err(warp::reject::custom)
                },
            )
    };

    // GET /my-rooms — rooms the authenticated user has joined
    let list_mine = {
        let chat_handle = chat_handle.clone();
        let sender = sender.clone();
        warp::path!("my-rooms")
            .and(warp::get())
            .and(with_auth(sender))
            .and(warp::any().map(move || chat_handle.clone()))
            .and_then(
                |session: ValidSession, chat_handle: ChatHandle| async move {
                    let (tx, rx) = oneshot::channel();
                    chat_handle
                        .sender
                        .send(ChatMessage::ListMyRooms {
                            login: session.login,
                            reply_to: tx,
                        })
                        .await
                        .map_err(|_| warp::reject::custom(ActorError::ActorDropped))?;

                    rx.await
                        .map_err(|_| warp::reject::custom(ActorError::ChannelDropped))?
                        .map(|rooms| {
                            let body: Vec<RoomResponse> =
                                rooms.into_iter().map(RoomResponse::from).collect();
                            warp::reply::json(&body)
                        })
                        .map_err(warp::reject::custom)
                },
            )
    };

    // POST /room — find-or-create a room (same semantics as WS Join)
    let create = {
        let chat_handle = chat_handle.clone();
        warp::path!("room")
            .and(warp::post())
            .and(with_auth(sender))
            .and(warp::body::json::<CreateRoomRequest>())
            .and(warp::any().map(move || chat_handle.clone()))
            .and_then(
                |session: ValidSession,
                 req: CreateRoomRequest,
                 chat_handle: ChatHandle| async move {
                    let (tx, rx) = oneshot::channel();
                    chat_handle
                        .sender
                        .send(ChatMessage::Join {
                            room_name: req.name,
                            login: session.login,
                            reply_to: tx,
                        })
                        .await
                        .map_err(|_| warp::reject::custom(ActorError::ActorDropped))?;

                    rx.await
                        .map_err(|_| warp::reject::custom(ActorError::ChannelDropped))?
                        .map(|result| {
                            warp::reply::with_status(
                                warp::reply::json(&RoomResponse {
                                    id: result.room_id,
                                    name: result.room_name,
                                    created_at: String::new(),
                                }),
                                warp::http::StatusCode::CREATED,
                            )
                        })
                        .map_err(warp::reject::custom)
                },
            )
    };

    list_all.or(list_mine).or(create)
}
